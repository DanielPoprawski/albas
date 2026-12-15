use super::*;
use crate::admin_db::*;
use crate::auth::{account_for, mint_token, token_hash, Authed};
use crate::schema::{init_db, table_columns, test_db, OWNER};
use crate::sync::{apply_sync, Change, SyncReq};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use rusqlite::{params, OptionalExtension};
use std::sync::Arc;

fn mem(owner_token: Option<&str>) -> Connection {
    test_db(owner_token)
}

fn make_account(c: &Connection, name: &str) -> i64 {
    c.execute(
        "INSERT INTO accounts (name, created_at) VALUES (?1, 0)",
        params![name],
    )
    .unwrap();
    c.last_insert_rowid()
}

fn auth_headers(token: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert("authorization", format!("Bearer {token}").parse().unwrap());
    headers
}

fn change(tbl: &str, pk: &str, payload: &str, updated_at: i64) -> Change {
    Change {
        tbl: tbl.into(),
        pk: pk.into(),
        payload: serde_json::from_str(payload).unwrap(),
        updated_at,
        deleted: false,
        seq: 0,
    }
}

fn req(changes: Vec<Change>) -> SyncReq {
    SyncReq {
        since: 0,
        changes,
        shared_since: 0,
        grant_rev: 0,
    }
}

fn grant(c: &Connection, owner: i64, grantee: i64) {
    c.execute(
        "INSERT INTO shares (owner_id, grantee_id) VALUES (?1, ?2)
         ON CONFLICT(owner_id, grantee_id) DO NOTHING",
        params![owner, grantee],
    )
    .unwrap();
    c.execute(
        "UPDATE accounts SET grant_rev = grant_rev + 1 WHERE id = ?1",
        [grantee],
    )
    .unwrap();
}

fn make_passkey(c: &Connection, account: i64, cred: &str) -> i64 {
    c.execute(
        "INSERT INTO passkeys (account_id, cred_id, passkey_json, created_at)
         VALUES (?1, ?2, '{}', 0)",
        params![account, cred],
    )
    .unwrap();
    c.last_insert_rowid()
}

fn grant_rev(c: &Connection, id: i64) -> i64 {
    c.query_row("SELECT grant_rev FROM accounts WHERE id = ?1", [id], |r| {
        r.get(0)
    })
    .unwrap()
}

#[test]
fn rename_validates_and_bumps_grantees() {
    let c = mem(None);
    let alice = make_account(&c, "alice");
    let bob = make_account(&c, "bob");
    make_account(&c, "carol");
    grant(&c, alice, bob);
    let rev = grant_rev(&c, bob);

    assert!(matches!(
        rename_account_db(&c, "alice", "bad name!"),
        Err(AdminError::Invalid(_))
    ));
    assert!(matches!(
        rename_account_db(&c, "missing", "fine"),
        Err(AdminError::NotFound)
    ));
    assert!(matches!(
        rename_account_db(&c, "alice", "carol"),
        Err(AdminError::Conflict(_))
    ));
    assert!(matches!(
        rename_account_db(&c, "owner", "boss"),
        Err(AdminError::Conflict(_))
    ));
    assert!(matches!(
        rename_account_db(&c, "alice", OWNER),
        Err(AdminError::Conflict(_))
    ));
    assert_eq!(
        grant_rev(&c, bob),
        rev,
        "failed renames must not bump grantees"
    );

    rename_account_db(&c, "alice", "alicia").unwrap();
    let name: String = c
        .query_row("SELECT name FROM accounts WHERE id = ?1", [alice], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(name, "alicia");
    // Bob caches alice's shared rows under her old name; his snapshot must
    // be invalidated exactly as a revocation would.
    assert_eq!(grant_rev(&c, bob), rev + 1);
}

#[test]
fn deleting_last_passkey_needs_another_login_method() {
    let c = mem(None);
    let a = make_account(&c, "a");
    let only = make_passkey(&c, a, "cred1");

    assert!(matches!(
        delete_passkey_db(&c, "missing", only),
        Err(AdminError::NotFound)
    ));
    assert!(matches!(
        delete_passkey_db(&c, "a", 999),
        Err(AdminError::NotFound)
    ));
    assert!(matches!(
        delete_passkey_db(&c, "a", only),
        Err(AdminError::Conflict(_))
    ));

    let second = make_passkey(&c, a, "cred2");
    assert!(
        delete_passkey_db(&c, "a", second).is_ok(),
        "not the last one"
    );
    assert!(matches!(
        delete_passkey_db(&c, "a", only),
        Err(AdminError::Conflict(_))
    ));

    c.execute("UPDATE accounts SET password_hash = 'x' WHERE id = ?1", [a])
        .unwrap();
    assert!(
        delete_passkey_db(&c, "a", only).is_ok(),
        "password remains as a way in"
    );

    let b = make_account(&c, "b");
    let bs = make_passkey(&c, b, "cred3");
    c.execute(
        "UPDATE accounts SET google_email = 'b@example.com' WHERE id = ?1",
        [b],
    )
    .unwrap();
    assert!(
        delete_passkey_db(&c, "b", bs).is_ok(),
        "google link counts too"
    );
}

#[test]
fn passkey_delete_is_scoped_to_the_named_account() {
    let c = mem(None);
    let a = make_account(&c, "a");
    make_account(&c, "b");
    make_passkey(&c, a, "cred1");
    let target = make_passkey(&c, a, "cred2");
    assert!(matches!(
        delete_passkey_db(&c, "b", target),
        Err(AdminError::NotFound)
    ));
    let still: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM passkeys WHERE id = ?1",
            [target],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(still, 1);
}

#[test]
fn clear_password_needs_another_login_method() {
    let c = mem(None);
    let a = make_account(&c, "a");

    assert!(matches!(
        clear_password_db(&c, "missing"),
        Err(AdminError::NotFound)
    ));
    assert!(
        clear_password_db(&c, "a").is_ok(),
        "no password set: idempotent no-op"
    );

    c.execute("UPDATE accounts SET password_hash = 'x' WHERE id = ?1", [a])
        .unwrap();
    assert!(
        matches!(clear_password_db(&c, "a"), Err(AdminError::Conflict(_))),
        "only credential"
    );

    make_passkey(&c, a, "cred1");
    clear_password_db(&c, "a").unwrap();
    let has: bool = c
        .query_row(
            "SELECT password_hash IS NOT NULL FROM accounts WHERE id = ?1",
            [a],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!has);
}

/// The core merge rule: a stale edit must not clobber a newer one, in
/// either arrival order.
#[test]
fn last_write_wins_regardless_of_arrival_order() {
    let mut c = mem(None);
    let acct = make_account(&c, "a");
    let tx = c.transaction().unwrap();

    let push = |r: &SyncReq| apply_sync(&tx, acct, r).unwrap();
    push(&req(vec![change("habits", "a", "{\"name\":\"new\"}", 200)]));
    push(&req(vec![change("habits", "a", "{\"name\":\"old\"}", 100)]));
    let got: String = tx
        .query_row("SELECT payload FROM rows WHERE pk = 'a'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        got, "{\"name\":\"new\"}",
        "older edit must not overwrite newer"
    );

    push(&req(vec![change("habits", "b", "{\"name\":\"old\"}", 100)]));
    push(&req(vec![change("habits", "b", "{\"name\":\"new\"}", 200)]));
    let got: String = tx
        .query_row("SELECT payload FROM rows WHERE pk = 'b'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(got, "{\"name\":\"new\"}", "newer edit must overwrite older");
}

/// A rejected write must not advance the row's seq, or clients would pull
/// a row whose contents did not change.
#[test]
fn rejected_write_leaves_seq_alone() {
    let mut c = mem(None);
    let acct = make_account(&c, "a");
    let tx = c.transaction().unwrap();
    let first = apply_sync(&tx, acct, &req(vec![change("events", "e", "{}", 500)])).unwrap();
    let seq_before: i64 = tx
        .query_row("SELECT seq FROM rows WHERE pk = 'e'", [], |r| r.get(0))
        .unwrap();
    let second = apply_sync(&tx, acct, &req(vec![change("events", "e", "{}", 400)])).unwrap();
    let seq_after: i64 = tx
        .query_row("SELECT seq FROM rows WHERE pk = 'e'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(seq_before, seq_after);
    assert_eq!(second.seq, first.seq);
    assert_eq!(second.shared_seq, first.shared_seq);
}

/// The point of accounts: two people on one server, same table and pk,
/// and neither ever pulls the other's rows as their own.
#[test]
fn accounts_are_isolated_from_each_other() {
    let mut c = mem(None);
    let alice = make_account(&c, "alice");
    let bob = make_account(&c, "bob");
    let tx = c.transaction().unwrap();

    apply_sync(
        &tx,
        alice,
        &req(vec![change("habits", "h1", "{\"name\":\"run\"}", 100)]),
    )
    .unwrap();
    apply_sync(
        &tx,
        bob,
        &req(vec![change("habits", "h1", "{\"name\":\"read\"}", 100)]),
    )
    .unwrap();

    let alice_pull = apply_sync(&tx, alice, &req(vec![])).unwrap();
    assert_eq!(alice_pull.changes.len(), 1);
    assert_eq!(alice_pull.changes[0].payload["name"], "run");
    assert!(alice_pull.shared.is_empty());

    let bob_pull = apply_sync(&tx, bob, &req(vec![])).unwrap();
    assert_eq!(bob_pull.changes.len(), 1);
    assert_eq!(bob_pull.changes[0].payload["name"], "read");
    assert!(bob_pull.shared.is_empty());
}

/// Multiple tokens resolve to the same account, and revoking one leaves
/// the others working — the per-device credential model.
#[test]
fn token_auth_via_tokens_table() {
    let c = mem(None);
    let alice = make_account(&c, "alice");
    let t1 = mint_token(&c, alice, "laptop").unwrap();
    let t2 = mint_token(&c, alice, "phone").unwrap();

    assert_eq!(account_for(&c, &auth_headers(&t1)), Some(alice));
    assert_eq!(account_for(&c, &auth_headers(&t2)), Some(alice));
    assert_eq!(account_for(&c, &auth_headers("wrong-token-000000")), None);

    c.execute(
        "DELETE FROM tokens WHERE token_hash = ?1",
        [token_hash(&t1)],
    )
    .unwrap();
    assert_eq!(account_for(&c, &auth_headers(&t1)), None);
    assert_eq!(account_for(&c, &auth_headers(&t2)), Some(alice));
}

/// `ALBAS_SYNC_TOKEN` keeps working: it creates the owner account on a
/// fresh database and re-keys the env credential when the value changes,
/// without touching tokens minted elsewhere (passkey logins).
#[test]
fn owner_token_bootstraps_and_rotates() {
    let mut c = mem(Some("first-owner-token-x"));
    let owner: i64 = c
        .query_row(
            "SELECT account_id FROM tokens WHERE token_hash = ?1",
            [token_hash("first-owner-token-x")],
            |r| r.get(0),
        )
        .unwrap();
    let device = mint_token(&c, owner, "passkey").unwrap();

    init_db(&mut c, Some("second-owner-token-x")).unwrap();
    let owner2: i64 = c
        .query_row(
            "SELECT account_id FROM tokens WHERE token_hash = ?1",
            [token_hash("second-owner-token-x")],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(owner, owner2, "rotation must re-key the same account");
    let old_env: Option<i64> = c
        .query_row(
            "SELECT id FROM tokens WHERE token_hash = ?1",
            [token_hash("first-owner-token-x")],
            |r| r.get(0),
        )
        .optional()
        .unwrap();
    assert!(old_env.is_none(), "the previous env token must be revoked");
    assert_eq!(
        account_for(&c, &auth_headers(&device)),
        Some(owner),
        "device tokens must survive env rotation"
    );
    let n: i64 = c
        .query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 1);
}

/// A pre-account database is migrated in place: rows land under `owner`
/// with their seq preserved, so existing clients' watermarks stay valid.
#[test]
fn legacy_v1_database_migrates_rows_to_owner() {
    let mut c = Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE rows (
           tbl TEXT NOT NULL, pk TEXT NOT NULL, payload TEXT NOT NULL,
           updated_at INTEGER NOT NULL, deleted INTEGER NOT NULL DEFAULT 0,
           seq INTEGER NOT NULL, PRIMARY KEY (tbl, pk));
         CREATE INDEX rows_seq ON rows(seq);
         INSERT INTO rows VALUES ('habits', 'h1', '{\"name\":\"run\"}', 100, 0, 7);
         INSERT INTO rows VALUES ('tasks', 't1', '{\"title\":\"milk\"}', 200, 1, 8);",
    )
    .unwrap();

    assert!(
        init_db(&mut c, None).is_err(),
        "migration without ALBAS_SYNC_TOKEN must fail loudly, not orphan rows"
    );
    init_db(&mut c, Some("legacy-owner-token-x")).unwrap();

    let owner_id: i64 = c
        .query_row("SELECT id FROM accounts WHERE name = 'owner'", [], |r| {
            r.get(0)
        })
        .unwrap();
    let rows: Vec<(i64, String, i64)> = c
        .prepare("SELECT account_id, pk, seq FROM rows ORDER BY seq")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(
        rows,
        vec![(owner_id, "h1".into(), 7), (owner_id, "t1".into(), 8)]
    );
    assert_eq!(
        account_for(&c, &auth_headers("legacy-owner-token-x")),
        Some(owner_id)
    );

    // And a second startup is a no-op, not a second migration.
    init_db(&mut c, Some("legacy-owner-token-x")).unwrap();
    let n: i64 = c
        .query_row("SELECT COUNT(*) FROM rows", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 2);
}

/// The short-lived accounts schema that still kept `token_hash` on the
/// accounts table migrates its credentials into `tokens`.
#[test]
fn legacy_v2_accounts_schema_migrates_tokens_out() {
    let mut c = Connection::open_in_memory().unwrap();
    c.execute_batch(&format!(
        "CREATE TABLE accounts (
           id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE,
           token_hash TEXT NOT NULL UNIQUE, created_at INTEGER NOT NULL);
         CREATE TABLE rows (
           account_id INTEGER NOT NULL REFERENCES accounts(id), tbl TEXT NOT NULL, pk TEXT NOT NULL,
           payload TEXT NOT NULL, updated_at INTEGER NOT NULL,
           deleted INTEGER NOT NULL DEFAULT 0, seq INTEGER NOT NULL,
           PRIMARY KEY (account_id, tbl, pk));
         CREATE INDEX rows_account_seq ON rows(account_id, seq);
         INSERT INTO accounts VALUES (1, 'owner', '{}', 10);
         INSERT INTO accounts VALUES (2, 'sarah', '{}', 20);
         INSERT INTO rows VALUES (2, 'habits', 'h1', '{{}}', 100, 0, 3);",
        token_hash("owner-env-token-xx"),
        token_hash("sarah-token-yyyyyy"),
    ))
    .unwrap();

    init_db(&mut c, Some("owner-env-token-xx")).unwrap();

    assert_eq!(
        account_for(&c, &auth_headers("owner-env-token-xx")),
        Some(1)
    );
    assert_eq!(
        account_for(&c, &auth_headers("sarah-token-yyyyyy")),
        Some(2)
    );
    let cols = table_columns(&c, "accounts").unwrap();
    assert!(!cols.iter().any(|n| n == "token_hash"));
    assert!(cols.iter().any(|n| n == "grant_rev"));
    // The owner's imported credential was claimed as the env token, not doubled.
    let n: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM tokens WHERE account_id = 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 1);
    let label: String = c
        .query_row("SELECT label FROM tokens WHERE account_id = 1", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(label, "env");
    // Rows survived untouched.
    let seq: i64 = c
        .query_row("SELECT seq FROM rows WHERE pk = 'h1'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(seq, 3);
    // The rebuild renamed `accounts` away and dropped it; the child tables'
    // REFERENCES clauses must still name `accounts`, or every insert fails
    // the moment foreign keys are enforced.
    let parent: String = c
        .query_row(
            "SELECT \"table\" FROM pragma_foreign_key_list('rows')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(parent, "accounts");
    c.pragma_update(None, "foreign_keys", true).unwrap();
    c.execute(
        "INSERT INTO rows (account_id, tbl, pk, payload, updated_at, deleted, seq)
         VALUES (2, 'habits', 'h2', '{}', 101, 0, 4)",
        [],
    )
    .unwrap();
}

/// Sharing exposes exactly the granted table groups, to exactly the
/// grantee — never a table outside the synced set, never a third account.
#[test]
fn share_filtering_and_isolation() {
    let mut c = mem(None);
    let alice = make_account(&c, "alice");
    let bob = make_account(&c, "bob");
    let carol = make_account(&c, "carol");
    grant(&c, alice, bob);
    let tx = c.transaction().unwrap();

    apply_sync(
        &tx,
        alice,
        &req(vec![
            change("seeds", "s1", "{\"title\":\"dinner\"}", 100),
            change("done", "s1\u{1}2026-01-01", "{\"value\":1}", 100),
            change("lists", "l1", "{\"name\":\"Work\"}", 100),
            change("tags", "t1", "{\"name\":\"errand\"}", 100),
            change("scratch", "x1", "{\"n\":1}", 100),
        ]),
    )
    .unwrap();

    let bob_pull = apply_sync(
        &tx,
        bob,
        &SyncReq {
            since: 0,
            changes: vec![],
            shared_since: 0,
            grant_rev: 1,
        },
    )
    .unwrap();
    let tbls: Vec<&str> = bob_pull.shared.iter().map(|s| s.tbl.as_str()).collect();
    for t in ["seeds", "done", "lists", "tags"] {
        assert!(tbls.contains(&t), "{t} rides along with the grant");
    }
    assert!(
        !tbls.contains(&"scratch"),
        "a table outside the synced set is never shareable"
    );
    assert!(bob_pull.shared.iter().all(|s| s.from == "alice"));
    assert!(
        bob_pull.changes.is_empty(),
        "shared rows must not appear as own rows"
    );

    let carol_pull = apply_sync(&tx, carol, &req(vec![])).unwrap();
    assert!(carol_pull.shared.is_empty(), "no grant, no data");
}

/// A grant-revision mismatch yields a full tombstone-free snapshot and the
/// new revision; a matching revision yields an incremental pull that does
/// carry tombstones.
#[test]
fn grant_rev_mismatch_sends_full_snapshot() {
    let mut c = mem(None);
    let alice = make_account(&c, "alice");
    let bob = make_account(&c, "bob");
    grant(&c, alice, bob);
    let tx = c.transaction().unwrap();

    apply_sync(
        &tx,
        alice,
        &req(vec![
            change("seeds", "e1", "{\"title\":\"kept\"}", 100),
            Change {
                deleted: true,
                ..change("seeds", "e2", "{\"title\":\"gone\"}", 100)
            },
        ]),
    )
    .unwrap();

    // Stale rev (0 ≠ 1): full snapshot, tombstone omitted.
    let stale = apply_sync(
        &tx,
        bob,
        &SyncReq {
            since: 0,
            changes: vec![],
            shared_since: 999,
            grant_rev: 0,
        },
    )
    .unwrap();
    assert_eq!(stale.grant_rev, 1);
    assert_eq!(
        stale.shared.len(),
        1,
        "sharedSince is ignored on mismatch; tombstones dropped"
    );
    assert_eq!(stale.shared[0].pk, "e1");

    // Matching rev: incremental from sharedSince, tombstones included.
    let shared_since = stale.shared_seq;
    apply_sync(
        &tx,
        alice,
        &req(vec![Change {
            deleted: true,
            ..change("seeds", "e1", "{}", 200)
        }]),
    )
    .unwrap();
    let incr = apply_sync(
        &tx,
        bob,
        &SyncReq {
            since: 0,
            changes: vec![],
            shared_since,
            grant_rev: 1,
        },
    )
    .unwrap();
    assert_eq!(incr.shared.len(), 1);
    assert!(
        incr.shared[0].deleted,
        "incremental pulls must carry tombstones"
    );
}

/// Changing or revoking a grant bumps the grantee's revision so their next
/// sync rebuilds the shared cache.
#[test]
fn share_changes_bump_grantee_rev() {
    let c = mem(None);
    let alice = make_account(&c, "alice");
    let bob = make_account(&c, "bob");
    let rev = |id: i64| -> i64 {
        c.query_row("SELECT grant_rev FROM accounts WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .unwrap()
    };
    assert_eq!(rev(bob), 0);
    grant(&c, alice, bob);
    assert_eq!(rev(bob), 1);
    grant(&c, alice, bob);
    assert_eq!(rev(bob), 2, "re-granting still bumps");
    assert_eq!(rev(alice), 0, "the owner's own rev is untouched");
}

#[test]
fn create_account_mints_a_token_whose_hash_is_stored() {
    let c = mem(None);
    let (id, token) = create_account_db(&c, " alice ").unwrap();
    let name: String = c
        .query_row("SELECT name FROM accounts WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(name, "alice", "trimmed");
    let (stored, label): (String, String) = c
        .query_row(
            "SELECT token_hash, label FROM tokens WHERE account_id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(stored, token_hash(&token));
    assert_eq!(label, "admin");
    assert_eq!(
        account_for(&c, &auth_headers(&token)),
        Some(id),
        "the printed token signs in"
    );

    assert!(matches!(
        create_account_db(&c, "alice"),
        Err(AdminError::Conflict(_))
    ));
    assert!(matches!(
        create_account_db(&c, "bad name!"),
        Err(AdminError::Invalid(_))
    ));
    assert!(matches!(
        create_account_db(&c, ""),
        Err(AdminError::Invalid(_))
    ));
}

/// Everything anchored to the account goes, grantees are bumped (before
/// the shares that identify them are deleted), and accounts that shared
/// *to* it are left alone.
#[test]
fn delete_account_cascades_and_bumps_grantees() {
    let c = mem(None);
    let alice = make_account(&c, "alice");
    let bob = make_account(&c, "bob");
    let carol = make_account(&c, "carol");
    mint_token(&c, alice, "laptop").unwrap();
    make_passkey(&c, alice, "cred1");
    c.execute(
        "INSERT INTO rows (account_id, tbl, pk, payload, updated_at, deleted, seq)
         VALUES (?1, 'habits', 'h1', '{}', 0, 0, 1)",
        [alice],
    )
    .unwrap();
    grant(&c, alice, bob); // alice -> bob: bob must rebuild
    grant(&c, carol, alice); // carol -> alice: carol is untouched
    let bob_rev = grant_rev(&c, bob);
    let carol_rev = grant_rev(&c, carol);

    assert!(matches!(
        delete_account_db(&c, "missing"),
        Err(AdminError::NotFound)
    ));
    delete_account_db(&c, "alice").unwrap();

    assert_eq!(grant_rev(&c, bob), bob_rev + 1);
    assert_eq!(grant_rev(&c, carol), carol_rev);
    let count = |sql: &str| -> i64 { c.query_row(sql, [alice], |r| r.get(0)).unwrap() };
    assert_eq!(count("SELECT COUNT(*) FROM accounts WHERE id = ?1"), 0);
    assert_eq!(count("SELECT COUNT(*) FROM rows WHERE account_id = ?1"), 0);
    assert_eq!(
        count("SELECT COUNT(*) FROM tokens WHERE account_id = ?1"),
        0
    );
    assert_eq!(
        count("SELECT COUNT(*) FROM passkeys WHERE account_id = ?1"),
        0
    );
    assert_eq!(
        count("SELECT COUNT(*) FROM shares WHERE owner_id = ?1 OR grantee_id = ?1"),
        0
    );
    assert!(matches!(
        delete_account_db(&c, "alice"),
        Err(AdminError::NotFound)
    ));
}

/// `account list` needs tokens, passkeys and a row count inline — this is
/// the whole reason the listing grew past `{name, created_at}`.
#[test]
fn list_accounts_includes_tokens_passkeys_and_rows() {
    let c = mem(None);
    let alice = make_account(&c, "alice");
    mint_token(&c, alice, "laptop").unwrap();
    make_passkey(&c, alice, "cred1");
    c.execute(
        "INSERT INTO rows (account_id, tbl, pk, payload, updated_at, deleted, seq)
         VALUES (?1, 'habits', 'h1', '{}', 0, 0, 1)",
        [alice],
    )
    .unwrap();
    c.execute(
        "UPDATE accounts SET totp_secret = 's', totp_confirmed = 0 WHERE id = ?1",
        [alice],
    )
    .unwrap();

    let out = list_accounts_db(&c).unwrap();
    let acct = out.iter().find(|a| a.name == "alice").unwrap();
    assert_eq!(acct.tokens.len(), 1);
    assert_eq!(acct.tokens[0].label, "laptop");
    assert_eq!(acct.passkeys.len(), 1);
    assert_eq!(acct.row_count, 1);
    assert!(!acct.has_password);
    assert!(!acct.totp_enabled, "unconfirmed enrollment reads as off");
}

/// The admin pair is named explicitly, listed server-wide, and still bumps
/// the grantee's `grant_rev` like the self-service routes do.
#[test]
fn set_share_grants_then_removes() {
    let c = mem(None);
    let alice = make_account(&c, "alice");
    let bob = make_account(&c, "bob");

    set_share_db(&c, "alice", "bob", true).unwrap();
    let list = list_shares_db(&c).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(
        (list[0].owner_name.as_str(), list[0].grantee_name.as_str()),
        ("alice", "bob")
    );
    assert_eq!(grant_rev(&c, bob), 1);

    set_share_db(&c, "alice", "bob", true).unwrap();
    let list = list_shares_db(&c).unwrap();
    assert_eq!(list.len(), 1, "granting again is not a second row");
    assert_eq!(grant_rev(&c, bob), 2, "but it still bumps");

    set_share_db(&c, "alice", "bob", false).unwrap();
    assert!(list_shares_db(&c).unwrap().is_empty());
    assert_eq!(grant_rev(&c, bob), 3, "removal bumps too");
    assert_eq!(grant_rev(&c, alice), 0, "the owner's own rev is untouched");

    assert!(matches!(
        set_share_db(&c, "alice", "nobody", true),
        Err(AdminError::NotFound)
    ));
    assert!(matches!(
        set_share_db(&c, "alice", "alice", true),
        Err(AdminError::Invalid(_))
    ));
}

#[test]
fn label_revoke_and_clear_totp_are_scoped_to_the_named_account() {
    let c = mem(None);
    let alice = make_account(&c, "alice");
    make_account(&c, "bob");
    let pk = make_passkey(&c, alice, "cred1");
    mint_token(&c, alice, "laptop").unwrap();
    let tok: i64 = c
        .query_row(
            "SELECT id FROM tokens WHERE account_id = ?1",
            [alice],
            |r| r.get(0),
        )
        .unwrap();
    c.execute(
        "UPDATE accounts SET totp_secret = 's', totp_confirmed = 1 WHERE id = ?1",
        [alice],
    )
    .unwrap();

    assert!(matches!(
        label_passkey_db(&c, "bob", pk, Some("x")),
        Err(AdminError::NotFound)
    ));
    assert!(matches!(
        label_passkey_db(&c, "alice", pk, Some(&"x".repeat(65))),
        Err(AdminError::Invalid(_))
    ));
    label_passkey_db(&c, "alice", pk, Some(" YubiKey ")).unwrap();
    let label: Option<String> = c
        .query_row("SELECT label FROM passkeys WHERE id = ?1", [pk], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(label.as_deref(), Some("YubiKey"));
    label_passkey_db(&c, "alice", pk, None).unwrap();
    let label: Option<String> = c
        .query_row("SELECT label FROM passkeys WHERE id = ?1", [pk], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(label, None, "no label clears back to the derived name");

    assert!(matches!(
        revoke_token_db(&c, "bob", tok),
        Err(AdminError::NotFound)
    ));
    revoke_token_db(&c, "alice", tok).unwrap();
    let left: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM tokens WHERE account_id = ?1",
            [alice],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(left, 0);

    assert!(matches!(
        clear_totp_db(&c, "missing"),
        Err(AdminError::NotFound)
    ));
    clear_totp_db(&c, "alice").unwrap();
    let (secret, confirmed): (Option<String>, i64) = c
        .query_row(
            "SELECT totp_secret, totp_confirmed FROM accounts WHERE id = ?1",
            [alice],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert!(secret.is_none() && confirmed == 0);
}

// ---------------------------------------------------------------------------
// Handler-level tests: the routes `auth::Authed` guards, driven directly.
// ---------------------------------------------------------------------------

fn state_for(c: Connection) -> Arc<AppState> {
    Arc::new(AppState::for_test(c))
}

/// An `Authed` as the extractor would have produced it for `token`.
fn authed(account_id: i64, token: &str) -> Authed {
    Authed {
        account_id,
        token_hash: token_hash(token),
    }
}

async fn extract(state: &Arc<AppState>, headers: HeaderMap) -> Result<Authed, StatusCode> {
    use axum::extract::FromRequestParts;
    let mut req = axum::http::Request::builder().body(()).unwrap();
    *req.headers_mut() = headers;
    let (mut parts, _) = req.into_parts();
    Authed::from_request_parts(&mut parts, state)
        .await
        .map_err(|(status, _)| status)
}

/// The one place a bearer token turns into an identity: a real token
/// resolves (with the hash the session routes key on), and a missing,
/// unknown or expired one is a 401 before any handler runs.
#[tokio::test]
async fn authed_extractor_resolves_tokens_and_rejects_the_rest() {
    let c = mem(None);
    let alice = make_account(&c, "alice");
    let token = mint_token(&c, alice, "laptop").unwrap();
    let expired = mint_token(&c, alice, "old").unwrap();
    c.execute(
        "UPDATE tokens SET expires_at = ?1 WHERE token_hash = ?2",
        params![now_ms() - 1, token_hash(&expired)],
    )
    .unwrap();
    let state = state_for(c);

    let ok = extract(&state, auth_headers(&token)).await.unwrap();
    assert_eq!(ok.account_id, alice);
    assert_eq!(ok.token_hash, token_hash(&token));

    for headers in [
        HeaderMap::new(),
        auth_headers("not-a-token"),
        auth_headers(&expired),
    ] {
        assert_eq!(
            extract(&state, headers).await.unwrap_err(),
            StatusCode::UNAUTHORIZED
        );
    }
}

/// The sliding window: a token is refused once past `expires_at`, and a
/// use more than an hour after the last touch pushes both stamps forward —
/// while a use within the hour leaves them alone (no write per `/sync`).
#[test]
fn tokens_expire_and_slide_on_use() {
    let c = mem(None);
    let alice = make_account(&c, "alice");
    let token = mint_token(&c, alice, "laptop").unwrap();
    let hash = token_hash(&token);
    let stamps = |c: &Connection| -> (i64, i64) {
        c.query_row(
            "SELECT expires_at, last_used_at FROM tokens WHERE token_hash = ?1",
            [&hash],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
    };
    let now = now_ms();

    // Fresh: no touch within the hour.
    let before = stamps(&c);
    assert_eq!(account_for(&c, &auth_headers(&token)), Some(alice));
    assert_eq!(stamps(&c), before, "a recent token is not rewritten on use");

    // Idle for two hours: touched, expiry pushed out to a full window again.
    c.execute(
        "UPDATE tokens SET last_used_at = ?1, expires_at = ?2 WHERE token_hash = ?3",
        params![now - 2 * 60 * 60 * 1000, now + 1000, &hash],
    )
    .unwrap();
    assert_eq!(account_for(&c, &auth_headers(&token)), Some(alice));
    let (expires_at, last_used_at) = stamps(&c);
    assert!(last_used_at >= now);
    assert!(expires_at >= now + crate::auth::TOKEN_TTL_MS - 1000);

    // Past its expiry: gone, and never touched back to life.
    c.execute(
        "UPDATE tokens SET expires_at = ?1 WHERE token_hash = ?2",
        params![now - 1, &hash],
    )
    .unwrap();
    assert_eq!(account_for(&c, &auth_headers(&token)), None);
    assert_eq!(stamps(&c).0, now - 1);
}

/// Settings → Sessions: the list flags the calling session, revoking by id
/// is scoped to the caller's own account, "this device" and "everywhere
/// else" each leave exactly the right tokens behind.
#[tokio::test]
async fn token_routes_list_current_and_revoke_scoped() {
    use crate::tokens::*;
    let c = mem(None);
    let alice = make_account(&c, "alice");
    let bob = make_account(&c, "bob");
    let laptop = mint_token(&c, alice, "laptop").unwrap();
    let phone = mint_token(&c, alice, "phone").unwrap();
    let tablet = mint_token(&c, alice, "tablet").unwrap();
    let bobs = mint_token(&c, bob, "bob-laptop").unwrap();
    let id_of = |c: &Connection, token: &str| -> i64 {
        c.query_row(
            "SELECT id FROM tokens WHERE token_hash = ?1",
            [token_hash(token)],
            |r| r.get(0),
        )
        .unwrap()
    };
    let phone_id = id_of(&c, &phone);
    let bobs_id = id_of(&c, &bobs);
    let state = state_for(c);

    let listed = tokens_list(State(state.clone()), authed(alice, &laptop))
        .await
        .unwrap()
        .0;
    let json = serde_json::to_value(&listed).unwrap();
    let rows = json.as_array().unwrap();
    assert_eq!(rows.len(), 3, "only alice's tokens, never bob's");
    let current: Vec<&str> = rows
        .iter()
        .filter(|r| r["current"] == true)
        .map(|r| r["label"].as_str().unwrap())
        .collect();
    assert_eq!(current, ["laptop"]);

    // Another account's token id reads as not found, not as revoked.
    let err = tokens_delete_one(State(state.clone()), authed(alice, &laptop), Path(bobs_id))
        .await
        .unwrap_err();
    assert_eq!(err.0, StatusCode::NOT_FOUND);
    let ok = tokens_delete_one(State(state.clone()), authed(alice, &laptop), Path(phone_id))
        .await
        .unwrap();
    assert_eq!(ok, StatusCode::NO_CONTENT);

    let others = tokens_delete_others(State(state.clone()), authed(alice, &laptop))
        .await
        .unwrap();
    assert_eq!(others, StatusCode::NO_CONTENT);
    {
        let c = state.conn.lock().unwrap();
        assert_eq!(account_for(&c, &auth_headers(&laptop)), Some(alice));
        assert_eq!(account_for(&c, &auth_headers(&tablet)), None);
        assert_eq!(
            account_for(&c, &auth_headers(&bobs)),
            Some(bob),
            "bob untouched"
        );
    }

    let current = tokens_delete_current(State(state.clone()), authed(alice, &laptop))
        .await
        .unwrap();
    assert_eq!(current, StatusCode::NO_CONTENT);
    let c = state.conn.lock().unwrap();
    assert_eq!(account_for(&c, &auth_headers(&laptop)), None);
}

/// `/shares`: an unknown grantee is `{ok:false}` with a 200 (no name
/// probing), sharing with yourself is refused, and the two lists show each
/// side of a grant.
#[tokio::test]
async fn shares_routes_hide_unknown_names_and_refuse_self() {
    use crate::shares::*;
    let c = mem(None);
    let alice = make_account(&c, "alice");
    let bob = make_account(&c, "bob");
    let alice_token = mint_token(&c, alice, "t").unwrap();
    let bob_token = mint_token(&c, bob, "t").unwrap();
    let state = state_for(c);

    let unknown = shares_put(
        State(state.clone()),
        authed(alice, &alice_token),
        Path("nobody".into()),
    )
    .await
    .unwrap()
    .0;
    assert_eq!(unknown["ok"], false);

    let me = shares_put(
        State(state.clone()),
        authed(alice, &alice_token),
        Path("alice".into()),
    )
    .await
    .unwrap_err();
    assert_eq!(me.0, StatusCode::UNPROCESSABLE_ENTITY);

    let granted = shares_put(
        State(state.clone()),
        authed(alice, &alice_token),
        Path("bob".into()),
    )
    .await
    .unwrap()
    .0;
    assert_eq!(granted["ok"], true);

    let alices = serde_json::to_value(
        shares_get(State(state.clone()), authed(alice, &alice_token))
            .await
            .unwrap()
            .0,
    )
    .unwrap();
    assert_eq!(alices["outgoing"][0]["name"], "bob");
    assert_eq!(
        alices["outgoing"][0].as_object().unwrap().len(),
        1,
        "a grant is just a name"
    );
    assert!(alices["incoming"].as_array().unwrap().is_empty());
    let bobs = serde_json::to_value(
        shares_get(State(state.clone()), authed(bob, &bob_token))
            .await
            .unwrap()
            .0,
    )
    .unwrap();
    assert_eq!(bobs["incoming"][0]["name"], "alice");

    let removed = shares_delete(
        State(state.clone()),
        authed(alice, &alice_token),
        Path("bob".into()),
    )
    .await
    .unwrap()
    .0;
    assert_eq!(removed["ok"], true);
    let c = state.conn.lock().unwrap();
    let n: i64 = c
        .query_row("SELECT COUNT(*) FROM shares", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
}

/// The export hands back only live rows with their payloads; deleting the
/// account needs the password re-typed and then leaves nothing behind.
#[tokio::test]
async fn self_delete_needs_the_password_and_export_returns_live_rows() {
    use crate::account::*;
    let c = mem(None);
    let alice = make_account(&c, "alice");
    c.execute(
        "UPDATE accounts SET password_hash = ?1 WHERE id = ?2",
        params![
            crate::password::hash_password("CorrectHorseBattery1").unwrap(),
            alice
        ],
    )
    .unwrap();
    let token = mint_token(&c, alice, "t").unwrap();
    apply_sync(
        &c,
        alice,
        &req(vec![
            change("habits", "h1", r#"{"name":"run"}"#, 1),
            change("tasks", "t1", r#"{"title":"milk"}"#, 1),
        ]),
    )
    .unwrap();
    c.execute("UPDATE rows SET deleted = 1 WHERE pk = 't1'", [])
        .unwrap();
    let state = state_for(c);

    let export = account_export(State(state.clone()), authed(alice, &token))
        .await
        .unwrap()
        .0;
    assert_eq!(export["account"]["name"], "alice");
    let rows = export["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "tombstones are not part of an export");
    assert_eq!(rows[0]["pk"], "h1");
    assert_eq!(rows[0]["payload"]["name"], "run");

    let wrong = self_delete_account(
        State(state.clone()),
        authed(alice, &token),
        Json(serde_json::from_value(serde_json::json!({ "password": "nope-nope-nope" })).unwrap()),
    )
    .await
    .unwrap_err();
    assert_eq!(wrong.0, StatusCode::UNAUTHORIZED);

    let gone = self_delete_account(
        State(state.clone()),
        authed(alice, &token),
        Json(
            serde_json::from_value(serde_json::json!({ "password": "CorrectHorseBattery1" }))
                .unwrap(),
        ),
    )
    .await
    .unwrap();
    assert_eq!(gone, StatusCode::NO_CONTENT);
    let c = state.conn.lock().unwrap();
    for table in ["accounts", "rows", "tokens"] {
        let n: i64 = c
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "{table} must be empty");
    }
}

/// Nothing keyed on an account id may survive its deletion: the next
/// account to get that id would inherit the lockout, the spent TOTP steps,
/// the recovery codes and the claimed sign-in session.
#[test]
fn admin_delete_clears_lockout_recovery_and_sessions() {
    let c = mem(None);
    let alice = make_account(&c, "alice");
    crate::lockout::record_failure(&c, alice, "password").unwrap();
    c.execute_batch(&format!(
        "INSERT INTO totp_used (account_id, step) VALUES ({alice}, 1);
         INSERT INTO recovery_codes (account_id, code_hash, created_at) VALUES ({alice}, 'h', 0);
         INSERT INTO app_sessions (nonce_hash, account_id, token, created_at)
           VALUES ('n', {alice}, 't', 0);"
    ))
    .unwrap();

    delete_account_db(&c, "alice").unwrap();

    for table in [
        "auth_failures",
        "totp_used",
        "recovery_codes",
        "app_sessions",
    ] {
        let n: i64 = c
            .query_row(
                &format!("SELECT COUNT(*) FROM {table} WHERE account_id = ?1"),
                [alice],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 0, "{table} still references the deleted account");
    }
}

/// `ensure_column` is the whole migration story for a shipped table: it
/// adds what is missing, leaves what is there, and is safe to run twice.
#[test]
fn ensure_column_backfills_an_older_table() {
    use crate::schema::ensure_column;
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE widgets (id INTEGER PRIMARY KEY, name TEXT NOT NULL);
         INSERT INTO widgets (name) VALUES ('a');",
    )
    .unwrap();

    ensure_column(&c, "widgets", "colour", "TEXT NOT NULL DEFAULT 'red'").unwrap();
    ensure_column(&c, "widgets", "colour", "TEXT NOT NULL DEFAULT 'red'").unwrap();
    assert_eq!(
        table_columns(&c, "widgets").unwrap(),
        ["id", "name", "colour"]
    );
    let colour: String = c
        .query_row("SELECT colour FROM widgets WHERE name = 'a'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(colour, "red", "existing rows take the default");
}

/// `schema::open` turns foreign keys on: a child row for an account that
/// does not exist is refused, so a bug that forgot a delete step would
/// surface as an error rather than as an orphan.
#[test]
fn foreign_keys_are_enforced_after_open() {
    let c = mem(None);
    let err = c
        .execute(
            "INSERT INTO tokens (account_id, token_hash, label, created_at) VALUES (999, 'h', '', 0)",
            [],
        )
        .unwrap_err();
    assert!(err.to_string().contains("FOREIGN KEY"), "{err}");
}

/// The assembled router: `/sync` needs a bearer token, and the body limit
/// really is the 32 MiB nginx allows rather than axum's 2 MB default — a
/// device's first push is its whole history in one request.
#[tokio::test]
async fn router_rejects_unauthenticated_sync_and_oversized_bodies() {
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    let c = mem(None);
    let alice = make_account(&c, "alice");
    let token = mint_token(&c, alice, "t").unwrap();
    let state = state_for(c);
    let post = |body: Vec<u8>, auth: Option<&str>| {
        let mut req = Request::builder()
            .method("POST")
            .uri("/sync")
            .header("content-type", "application/json");
        if let Some(token) = auth {
            req = req.header("authorization", format!("Bearer {token}"));
        }
        req.body(Body::from(body)).unwrap()
    };
    let push = |payload_len: usize| {
        format!(
            r#"{{"since":0,"changes":[{{"tbl":"habits","pk":"big","payload":{{"blob":"{}"}},"updatedAt":1,"deleted":false}}]}}"#,
            "x".repeat(payload_len)
        )
        .into_bytes()
    };

    let anon = app(state.clone())
        .oneshot(post(push(1), None))
        .await
        .unwrap();
    assert_eq!(anon.status(), StatusCode::UNAUTHORIZED);

    // Well past axum's 2 MB default, well within nginx's 32 MiB.
    let big = app(state.clone())
        .oneshot(post(push(3 * 1024 * 1024), Some(&token)))
        .await
        .unwrap();
    assert_eq!(big.status(), StatusCode::OK);

    let too_big = app(state.clone())
        .oneshot(post(push(MAX_BODY_BYTES), Some(&token)))
        .await
        .unwrap();
    assert_eq!(too_big.status(), StatusCode::PAYLOAD_TOO_LARGE);

    let health = app(state)
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(health.status(), StatusCode::OK);
}

// ---------------------------------------------------------------------------
// AI assistants: OAuth sign-in, the `mcp` token scope, and `/mcp` itself.
// ---------------------------------------------------------------------------

/// One request through the assembled router: `(status, headers, body)`.
async fn send(
    state: &Arc<AppState>,
    method: &str,
    uri: &str,
    token: Option<&str>,
    content_type: &str,
    body: String,
) -> (StatusCode, HeaderMap, String) {
    use axum::body::Body;
    use tower::ServiceExt;
    let mut req = axum::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", content_type)
        .header("x-real-ip", "127.0.0.1");
    if let Some(token) = token {
        req = req.header("authorization", format!("Bearer {token}"));
    }
    let res = app(state.clone())
        .oneshot(req.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let (status, headers) = (res.status(), res.headers().clone());
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
}

/// Register → consent → token, then `/mcp` with that token: the code is
/// PKCE-bound and single-use, the token works on `/mcp` and nowhere else,
/// and a seed made through a tool reaches devices through `/sync`.
#[tokio::test]
async fn an_assistant_signs_in_with_oauth_and_edits_through_mcp() {
    let c = mem(None);
    let alice = make_account(&c, "alice");
    let session = mint_token(&c, alice, "browser").unwrap();
    let state = state_for(c);
    let json = "application/json";
    let form = "application/x-www-form-urlencoded";
    let callback = "https://claude.ai/api/mcp/auth_callback";

    // The 401 says where the flow starts, and that metadata is served.
    let (status, headers, _) = send(&state, "POST", "/mcp", None, json, "{}".into()).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let www = headers["www-authenticate"].to_str().unwrap();
    assert!(www.contains("https://albas.test/.well-known/oauth-protected-resource/api/mcp"));
    let (status, _, meta) = send(
        &state,
        "GET",
        "/.well-known/oauth-protected-resource/api/mcp",
        None,
        json,
        String::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(meta.contains(r#""resource":"https://albas.test/api/mcp""#));

    // Registration: https or loopback redirects only.
    let reg = |uri: &str| format!(r#"{{"redirect_uris":["{uri}"],"client_name":"Claude"}}"#);
    let (status, _, _) = send(
        &state,
        "POST",
        "/oauth/register",
        None,
        json,
        reg("http://evil.example/cb"),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _, body) =
        send(&state, "POST", "/oauth/register", None, json, reg(callback)).await;
    assert_eq!(status, StatusCode::CREATED);
    let client: serde_json::Value = serde_json::from_str(&body).unwrap();
    let client_id = client["client_id"].as_str().unwrap();

    // The consent page's lookup refuses a redirect the client never registered.
    let lookup = |redirect: &str| {
        format!(
            "/oauth/client?client_id={client_id}&redirect_uri={}",
            urlencoding::encode(redirect)
        )
    };
    let (status, _, body) = send(&state, "GET", &lookup(callback), None, json, String::new()).await;
    assert_eq!(
        (status, body.as_str()),
        (StatusCode::OK, r#"{"name":"Claude"}"#)
    );
    let (status, _, _) = send(
        &state,
        "GET",
        &lookup("https://evil.example/cb"),
        None,
        json,
        String::new(),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let verifier = "v".repeat(50);
    let approve = |s: &Arc<AppState>| {
        let body = format!(
            r#"{{"clientId":"{client_id}","redirectUri":"{callback}","codeChallenge":"{}","codeChallengeMethod":"S256"}}"#,
            crate::google::code_challenge(&verifier)
        );
        let s = s.clone();
        let session = session.clone();
        async move {
            let (status, _, body) =
                send(&s, "POST", "/oauth/authorize", Some(&session), json, body).await;
            assert_eq!(status, StatusCode::OK);
            serde_json::from_str::<serde_json::Value>(&body).unwrap()["code"]
                .as_str()
                .unwrap()
                .to_string()
        }
    };
    let exchange = |code: &str, verifier: &str| {
        format!(
            "grant_type=authorization_code&code={code}&client_id={client_id}&redirect_uri={}&code_verifier={verifier}",
            urlencoding::encode(callback)
        )
    };

    // A wrong verifier fails and burns the code.
    let code = approve(&state).await;
    let (status, _, body) = send(
        &state,
        "POST",
        "/oauth/token",
        None,
        form,
        exchange(&code, &"w".repeat(50)),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains("invalid_grant"));
    let (status, _, _) = send(
        &state,
        "POST",
        "/oauth/token",
        None,
        form,
        exchange(&code, &verifier),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let code = approve(&state).await;
    let (status, headers, body) = send(
        &state,
        "POST",
        "/oauth/token",
        None,
        form,
        exchange(&code, &verifier),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["cache-control"], "no-store");
    let token: serde_json::Value = serde_json::from_str(&body).unwrap();
    let token = token["access_token"].as_str().unwrap().to_string();

    // Scoped: `/mcp` only.
    let (status, _, _) = send(
        &state,
        "POST",
        "/sync",
        Some(&token),
        json,
        r#"{"since":0,"changes":[]}"#.into(),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, _) = send(&state, "GET", "/tokens", Some(&token), json, String::new()).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let rpc = |method: &str, params: serde_json::Value| {
        serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params })
            .to_string()
    };
    let (status, _, body) = send(
        &state,
        "POST",
        "/mcp",
        Some(&token),
        json,
        rpc("initialize", serde_json::json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains(r#""name":"albas""#));
    let note = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
    let (status, _, _) = send(&state, "POST", "/mcp", Some(&token), json, note.into()).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let create = rpc(
        "tools/call",
        serde_json::json!({ "name": "create_item", "arguments": { "title": "Dentist", "kind": "event", "date": "2026-12-18", "time": "15:00", "reminders": [60] } }),
    );
    let (status, _, body) = send(&state, "POST", "/mcp", Some(&token), json, create).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains(r#""isError":false"#), "{body}");

    // A device pulls it like any other row, and sees the assistant's session.
    let pulled = state
        .db(move |conn| Ok(apply_sync(conn, alice, &req(vec![])).unwrap()))
        .await
        .unwrap();
    let seed = pulled.changes.iter().find(|c| c.tbl == "seeds").unwrap();
    assert_eq!(
        (
            seed.payload["title"].as_str(),
            seed.payload["reminders"].as_str()
        ),
        (Some("Dentist"), Some("[60]"))
    );
    let (_, _, sessions) = send(
        &state,
        "GET",
        "/tokens",
        Some(&session),
        json,
        String::new(),
    )
    .await;
    assert!(sessions.contains("MCP: Claude"));
}
