//! Two-way sync against a self-hosted `albas-sync` endpoint (see `sync-server/`).
//!
//! The schema was already built for this: every syncable table carries
//! `updated_at` and a `deleted` tombstone, and every write in `db.rs` stamps
//! them. So a sync is just:
//!
//!   1. collect rows whose `updated_at` is newer than our push watermark,
//!   2. POST them and receive everything the server has seen since our pull
//!      watermark,
//!   3. apply those with last-write-wins on `updated_at`.
//!
//! The server stores opaque `(table, pk) -> payload` rows and never parses the
//! app's data, so adding a column here needs no server change — only an entry
//! in `TABLES` below.
//!
//! Settings are deliberately *not* synced: they are device-local preferences
//! (theme, layout, the endpoint itself) and some hold local-only markers.

use crate::db::{self, Db, err, now_ms};
use rusqlite::types::{Value as SqlValue, ValueRef};
use rusqlite::{Connection, ToSql};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Joins the parts of a composite primary key into the server's opaque `pk`.
/// U+0001 cannot occur in an id, ISO date, or any other key column we use.
const PK_SEP: char = '\u{1}';

pub(crate) const META_PULL_SEQ: &str = "sync_pull_seq";
pub(crate) const META_PUSH_AT: &str = "sync_push_at";
const META_LAST_AT: &str = "sync_last_at";
pub(crate) const META_SHARED_SEQ: &str = "sync_shared_seq";
pub(crate) const META_GRANT_REV: &str = "sync_grant_rev";

/// Settings keys holding the endpoint. Named with the `__` prefix: local-only,
/// never synced.
pub(crate) const URL_SETTING: &str = "__sync_url";
/// Endpoint this build defaults to when `__sync_url` was never written — a
/// fresh install can sync the moment it has a token, without anyone typing a
/// URL. A stored setting always wins, so pointing a device at a different
/// server still works. Mirrors `DEFAULT_SYNC_URL` in `src/syncServer.ts`;
/// note this form carries the `/sync` path, because `run` POSTs to it as-is.
/// The API lives under `/api` because the same origin also serves the sign-in
/// portal (`web/`) — nginx strips the prefix, so the routes here are unchanged.
pub(crate) const DEFAULT_URL: &str = "https://albas.danni-dev.com/api/sync";
/// Display name of the signed-in account (set by passkey login, cleared on
/// sign-out). Purely informational — the token is the actual identity.
pub(crate) const ACCOUNT_SETTING: &str = "__sync_account";

struct Spec {
    tbl: &'static str,
    pk: &'static [&'static str],
    cols: &'static [&'static str],
}

/// Mirrors the schema in `db.rs`. `updated_at`/`deleted` are handled separately
/// for every table and must not be listed in `cols`.
const TABLES: &[Spec] = &[
    Spec {
        tbl: "seeds",
        pk: &["id"],
        cols: &[
            "title",
            "notes",
            "color",
            "list",
            "tags",
            "important",
            "sort",
            "routine",
            "created_at",
            "date",
            "time",
            "end_date",
            "end_time",
            "repeat",
            "track",
            "reminders",
        ],
    },
    Spec {
        tbl: "done",
        pk: &["seed_id", "date"],
        cols: &["value"],
    },
    Spec {
        tbl: "lists",
        pk: &["id"],
        cols: &["name", "sort"],
    },
    Spec {
        tbl: "tags",
        pk: &["id"],
        cols: &["name", "color", "icon", "sort", "keywords"],
    },
];

/// Tables this build stopped syncing at v10 (`db.rs` folded them into
/// `seeds`/`done`/`lists`). The server keeps their rows forever, so they must
/// count as handled rather than unknown — an unknown row parks the pull
/// watermark (see `merge`), and these would pin it before the seed rows
/// forever.
const LEGACY_TABLES: &[&str] = &[
    "tasks",
    "habits",
    "habit_completions",
    "events",
    "periods",
    "categories",
];

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Change {
    tbl: String,
    pk: String,
    payload: serde_json::Value,
    updated_at: i64,
    deleted: bool,
    /// The server's sequence number for a pulled row (0 from a server too old
    /// to send one). Lets `merge` park the pull watermark just before a row
    /// this build cannot apply, so it is fetched again after an upgrade
    /// instead of being skipped forever. Never pushed.
    #[serde(default, skip_serializing)]
    seq: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SyncReq {
    since: i64,
    changes: Vec<Change>,
    /// Watermark and grant revision for the shared stream; an old server
    /// simply ignores them.
    shared_since: i64,
    grant_rev: i64,
}

/// A row another account shared with this one, cached verbatim in
/// `shared_rows` — never merged into the own tables, never pushed back.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SharedChange {
    from: String,
    tbl: String,
    pk: String,
    payload: serde_json::Value,
    updated_at: i64,
    deleted: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SyncRes {
    seq: i64,
    changes: Vec<Change>,
    /// Defaults keep a pre-sharing server working: absent fields mean "no
    /// shared data, revision 0", which applies as a no-op.
    #[serde(default)]
    shared: Vec<SharedChange>,
    #[serde(default)]
    shared_seq: i64,
    #[serde(default)]
    grant_rev: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncOutcome {
    pub pushed: usize,
    pub pulled: usize,
    /// Rows the server sent that this build could not apply — a column it does
    /// not know about. Surfaced rather than swallowed so a version mismatch
    /// between devices is visible instead of silently losing data.
    pub skipped: usize,
    /// True when the shared cache changed in any way (rows applied, removed,
    /// or wiped by a grant change) — the frontend refreshes its shared state
    /// on this, not just on `pulled`.
    pub shared_changed: bool,
    pub last_sync: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub configured: bool,
    pub url: Option<String>,
    pub account: Option<String>,
    pub last_sync: Option<String>,
}

fn val_to_json(v: ValueRef) -> serde_json::Value {
    match v {
        ValueRef::Null => serde_json::Value::Null,
        ValueRef::Integer(i) => serde_json::Value::from(i),
        ValueRef::Real(f) => serde_json::Value::from(f),
        ValueRef::Text(t) => serde_json::Value::String(String::from_utf8_lossy(t).into_owned()),
        // No BLOB columns exist in the schema; treat one as absent rather than panicking.
        ValueRef::Blob(_) => serde_json::Value::Null,
    }
}

fn json_to_sql(v: &serde_json::Value) -> SqlValue {
    match v {
        serde_json::Value::Null => SqlValue::Null,
        serde_json::Value::Bool(b) => SqlValue::Integer(*b as i64),
        serde_json::Value::Number(n) => match n.as_i64() {
            Some(i) => SqlValue::Integer(i),
            None => SqlValue::Real(n.as_f64().unwrap_or(0.0)),
        },
        serde_json::Value::String(s) => SqlValue::Text(s.clone()),
        // JSON columns (schedule, recurrence, …) round-trip as TEXT, so this
        // only fires if a payload nests something unexpected.
        other => SqlValue::Text(other.to_string()),
    }
}

/// `https://`, with no exemptions.
///
/// Plain `http://` used to be accepted against loopback so a locally-run
/// sync-server could be pointed at during development. That exemption is gone:
/// it was the only route by which a device could come to store
/// `http://localhost:8787/sync` in `__sync_url`, and a stored URL always beats
/// `DEFAULT_URL` — so one afternoon of local testing left that install syncing
/// to nothing, forever, with no error to explain it. There is one real server;
/// the setting now cannot name anything that isn't reachable over TLS.
///
/// Reinstating local testing means restoring the loopback arm here *and*
/// clearing the stored setting afterwards.
pub(crate) fn check_url(url: &str) -> Result<(), String> {
    if url.starts_with("https://") {
        return Ok(());
    }
    Err(
        "Sync URL must start with https:// — the sync token is the only credential, \
         so it can never travel in cleartext."
            .into(),
    )
}

fn collect(conn: &Connection, since: i64) -> rusqlite::Result<Vec<Change>> {
    let mut out = Vec::new();
    for spec in TABLES {
        let select = format!(
            "SELECT {}, {}, updated_at, deleted FROM {} WHERE updated_at > ?1",
            spec.pk.join(", "),
            spec.cols.join(", "),
            spec.tbl
        );
        let mut stmt = conn.prepare(&select)?;
        let n_pk = spec.pk.len();
        let n_col = spec.cols.len();
        let rows = stmt.query_map([since], |r| {
            let mut key = String::new();
            for i in 0..n_pk {
                if i > 0 {
                    key.push(PK_SEP);
                }
                key.push_str(&r.get::<_, String>(i)?);
            }
            let mut payload = serde_json::Map::new();
            for (i, col) in spec.cols.iter().enumerate() {
                payload.insert((*col).to_string(), val_to_json(r.get_ref(n_pk + i)?));
            }
            Ok(Change {
                tbl: spec.tbl.to_string(),
                pk: key,
                payload: serde_json::Value::Object(payload),
                updated_at: r.get(n_pk + n_col)?,
                deleted: r.get::<_, i64>(n_pk + n_col + 1)? != 0,
                seq: 0,
            })
        })?;
        for row in rows {
            out.push(row?);
        }
    }
    Ok(out)
}

/// Applies one incoming row. Returns false when the payload doesn't carry every
/// column this build expects, which means the row came from a newer schema.
fn apply_one(conn: &Connection, spec: &Spec, c: &Change) -> rusqlite::Result<bool> {
    let key_parts: Vec<&str> = c.pk.split(PK_SEP).collect();
    if key_parts.len() != spec.pk.len() {
        return Ok(false);
    }
    let Some(payload) = c.payload.as_object() else {
        return Ok(false);
    };
    if spec.cols.iter().any(|col| !payload.contains_key(*col)) {
        return Ok(false);
    }

    let all_cols: Vec<&str> = spec.pk.iter().chain(spec.cols.iter()).copied().collect();
    let placeholders: Vec<String> = (1..=all_cols.len() + 2).map(|i| format!("?{i}")).collect();
    let assignments: Vec<String> = spec
        .cols
        .iter()
        .map(|c| format!("{c} = excluded.{c}"))
        .collect();

    let sql = format!(
        "INSERT INTO {tbl} ({cols}, updated_at, deleted) VALUES ({ph})
         ON CONFLICT({pk}) DO UPDATE SET {sets}, updated_at = excluded.updated_at, deleted = excluded.deleted
         WHERE excluded.updated_at > {tbl}.updated_at",
        tbl = spec.tbl,
        cols = all_cols.join(", "),
        ph = placeholders.join(", "),
        pk = spec.pk.join(", "),
        sets = assignments.join(", "),
    );

    let mut values: Vec<SqlValue> = key_parts
        .iter()
        .map(|p| SqlValue::Text((*p).to_string()))
        .collect();
    for col in spec.cols {
        values.push(json_to_sql(&payload[*col]));
    }
    values.push(SqlValue::Integer(c.updated_at));
    values.push(SqlValue::Integer(c.deleted as i64));

    let params: Vec<&dyn ToSql> = values.iter().map(|v| v as &dyn ToSql).collect();
    conn.execute(&sql, params.as_slice())?;
    Ok(true)
}

/// One table's live rows as `(pk, payload)` — what `albas mcp` (`mcp.rs`)
/// reads through.
#[cfg(desktop)]
pub(crate) fn live_rows(
    conn: &Connection,
    tbl: &str,
) -> rusqlite::Result<Vec<(String, serde_json::Value)>> {
    Ok(collect(conn, i64::MIN)?
        .into_iter()
        .filter(|c| c.tbl == tbl && !c.deleted)
        .map(|c| (c.pk, c.payload))
        .collect())
}

/// A local edit from `albas mcp`, written as if it had arrived by sync: the
/// stamp is now (or just past the stored row's, should a device with a fast
/// clock have written it), so it wins here and the next sync pushes it.
#[cfg(desktop)]
pub(crate) fn put_row(
    conn: &Connection,
    tbl: &str,
    pk: &str,
    payload: serde_json::Value,
    deleted: bool,
) -> Result<(), String> {
    let spec = TABLES
        .iter()
        .find(|s| s.tbl == tbl)
        .ok_or("unknown table")?;
    let prev = collect(conn, i64::MIN)
        .map_err(db::err)?
        .into_iter()
        .find(|c| c.tbl == tbl && c.pk == pk)
        .map_or(0, |c| c.updated_at + 1);
    let change = Change {
        tbl: tbl.into(),
        pk: pk.into(),
        payload,
        updated_at: now_ms().max(prev),
        deleted,
        seq: 0,
    };
    match apply_one(conn, spec, &change).map_err(db::err)? {
        true => Ok(()),
        false => Err(format!("{tbl} row is missing a column")),
    }
}

/// Applies the shared stream to the `shared_rows` cache. A grant-revision
/// change means shares were granted/changed/revoked since our snapshot, so the
/// cache is wiped first and the server's full snapshot rebuilds it. Returns
/// true when anything changed.
fn apply_shared(
    conn: &Connection,
    shared: &[SharedChange],
    new_rev: i64,
    stored_rev: i64,
) -> rusqlite::Result<bool> {
    let mut changed = false;
    if new_rev != stored_rev {
        changed |= conn.execute("DELETE FROM shared_rows", [])? > 0;
    }
    for c in shared {
        if c.deleted {
            changed |= conn.execute(
                "DELETE FROM shared_rows WHERE owner = ?1 AND tbl = ?2 AND pk = ?3",
                rusqlite::params![c.from, c.tbl, c.pk],
            )? > 0;
        } else {
            conn.execute(
                "INSERT INTO shared_rows (owner, tbl, pk, payload, updated_at, deleted)
                 VALUES (?1, ?2, ?3, ?4, ?5, 0)
                 ON CONFLICT(owner, tbl, pk) DO UPDATE SET
                   payload = excluded.payload, updated_at = excluded.updated_at, deleted = 0",
                rusqlite::params![c.from, c.tbl, c.pk, c.payload.to_string(), c.updated_at],
            )?;
            changed = true;
        }
    }
    Ok(changed)
}

enum PostError {
    /// The server no longer accepts this device's token (revoked, expired, or
    /// the account is gone). Distinguished so `run` can sign the device out
    /// instead of retrying forever against a dead credential.
    Unauthorized,
    Other(String),
}

fn post(url: &str, token: &str, req: &SyncReq) -> Result<SyncRes, PostError> {
    let resp = ureq::post(url)
        .set("Authorization", &format!("Bearer {token}"))
        .timeout(Duration::from_secs(30))
        .send_json(req);

    match resp {
        Ok(r) => r
            .into_json::<SyncRes>()
            .map_err(|e| PostError::Other(format!("Bad response from server: {e}"))),
        Err(ureq::Error::Status(401, _)) => Err(PostError::Unauthorized),
        Err(ureq::Error::Status(code, _)) => {
            Err(PostError::Other(format!("Server returned HTTP {code}.")))
        }
        Err(e) => Err(PostError::Other(format!(
            "Couldn't reach the sync server: {e}"
        ))),
    }
}

struct Merge {
    applied: usize,
    skipped: usize,
    shared_changed: bool,
    /// The pull watermark to store: the server's `seq`, or one less than the
    /// first skipped row's `seq` so the next pull re-sends it (and everything
    /// after it — re-applying is idempotent under last-write-wins).
    pull_seq: i64,
}

/// Folds a pull into the own tables and the shared cache. Pure with respect to
/// the watermarks: the caller writes `meta`, so this can be tested on its own.
fn merge(tx: &Connection, res: &SyncRes, stored_grant_rev: i64) -> rusqlite::Result<Merge> {
    let mut applied = 0usize;
    let mut skipped = 0usize;
    let mut pull_seq = res.seq;
    for c in &res.changes {
        let ok = match TABLES.iter().find(|s| s.tbl == c.tbl) {
            Some(spec) => apply_one(tx, spec, c)?,
            None => LEGACY_TABLES.contains(&c.tbl.as_str()),
        };
        if ok {
            applied += 1;
        } else {
            skipped += 1;
            // Only a server that numbers its rows lets us hold the watermark;
            // `seq == 0` means it did not, and advancing is the best we can do.
            if c.seq > 0 {
                pull_seq = pull_seq.min(c.seq - 1);
            }
        }
    }
    let shared_changed = apply_shared(tx, &res.shared, res.grant_rev, stored_grant_rev)?;
    Ok(Merge {
        applied,
        skipped,
        shared_changed,
        pull_seq,
    })
}

pub(crate) fn sync_url(conn: &Connection) -> String {
    db::read_setting(conn, URL_SETTING)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_URL.to_string())
}

fn run(db: &Db) -> Result<SyncOutcome, String> {
    // The token lives in the OS keyring (desktop) or a dedicated mobile
    // settings key (see `token_store.rs`), never in this `conn`-scoped read —
    // `token_store::get` takes its own lock on `db.0`, so it must run before
    // or after this block, never inside it (the Mutex is not reentrant).
    let token = crate::token_store::get(db).ok_or("No sync token configured.")?;
    let (url, since, push_at, shared_since, grant_rev) = {
        let conn = db.0.lock().map_err(err)?;
        let url = sync_url(&conn);
        let meta_i64 = |key: &str| {
            db::read_meta(&conn, key)
                .and_then(|v| v.parse().ok())
                .unwrap_or(0i64)
        };
        (
            url.trim().to_string(),
            meta_i64(META_PULL_SEQ),
            meta_i64(META_PUSH_AT),
            meta_i64(META_SHARED_SEQ),
            meta_i64(META_GRANT_REV),
        )
    };
    check_url(&url)?;

    // Taken before collecting, so an edit made while the request is in flight
    // has updated_at > cutoff and is picked up by the next sync rather than lost.
    let cutoff = now_ms();
    let changes = {
        let conn = db.0.lock().map_err(err)?;
        collect(&conn, push_at).map_err(err)?
    };
    let pushed = changes.len();

    // The lock is released across the network call so the UI keeps working.
    let res = match post(
        &url,
        &token,
        &SyncReq {
            since,
            changes,
            shared_since,
            grant_rev,
        },
    ) {
        Ok(res) => res,
        Err(PostError::Unauthorized) => {
            // The credential is dead server-side; keeping the signed-in marker
            // would leave the UI claiming an account while every sync fails.
            crate::account::clear_session(db)?;
            return Err(
                "The server no longer accepts this device's sign-in. Sign in again.".into(),
            );
        }
        Err(PostError::Other(msg)) => return Err(msg),
    };

    let stamp = now_ms();
    let merged = {
        let mut guard = db.0.lock().map_err(err)?;
        let tx = guard.transaction().map_err(err)?;
        let merged = merge(&tx, &res, grant_rev).map_err(err)?;
        // `collect` is strictly-newer-than, so storing `cutoff - 1` re-pushes
        // at most one millisecond's rows if an edit landed during collection.
        for (key, val) in [
            (META_PULL_SEQ, merged.pull_seq),
            (META_PUSH_AT, cutoff - 1),
            (META_SHARED_SEQ, res.shared_seq),
            (META_GRANT_REV, res.grant_rev),
            (META_LAST_AT, stamp),
        ] {
            db::write_meta(&tx, key, &val.to_string()).map_err(err)?;
        }
        tx.commit().map_err(err)?;
        merged
    };

    Ok(SyncOutcome {
        pushed,
        pulled: merged.applied,
        skipped: merged.skipped,
        shared_changed: merged.shared_changed,
        last_sync: Some(stamp.to_string()),
    })
}

#[tauri::command]
pub async fn sync_now(app: tauri::AppHandle) -> Result<SyncOutcome, String> {
    // ureq is blocking and the merge holds the DB lock, so keep both off the
    // async runtime's worker threads — same shape as `fetch_ics`.
    crate::blocking(move || {
        use tauri::Manager;
        run(&app.state::<Db>())
    })
    .await
}

#[tauri::command]
pub fn sync_status(db: tauri::State<Db>) -> Result<SyncStatus, String> {
    let conn = db.0.lock().map_err(err)?;
    let url = Some(sync_url(&conn));
    let token = db::read_setting(&conn, crate::token_store::MARKER_SETTING)
        .filter(|s| !s.trim().is_empty());
    Ok(SyncStatus {
        configured: url.is_some() && token.is_some(),
        url,
        account: db::read_setting(&conn, ACCOUNT_SETTING).filter(|s| !s.trim().is_empty()),
        last_sync: db::read_meta(&conn, META_LAST_AT),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Db {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(&crate::db::test_schema()).unwrap();
        Db(std::sync::Mutex::new(conn))
    }

    #[test]
    fn url_check_allows_https_only() {
        assert!(check_url("https://sync.example.com/sync").is_ok());
        assert!(check_url(DEFAULT_URL).is_ok());
        // Loopback is no longer exempt — see check_url for why.
        assert!(check_url("http://localhost:8787/sync").is_err());
        assert!(check_url("http://127.0.0.1:8787/sync").is_err());
        assert!(check_url("http://192.168.1.10:8787/sync").is_err());
        assert!(check_url("ftp://example.com").is_err());
    }

    /// Every column named in TABLES must exist, or collect() fails at runtime
    /// on a real database rather than here.
    #[test]
    fn table_specs_match_the_schema() {
        let d = db();
        let conn = d.0.lock().unwrap();
        for spec in TABLES {
            let sql = format!(
                "SELECT {}, {}, updated_at, deleted FROM {} LIMIT 0",
                spec.pk.join(", "),
                spec.cols.join(", "),
                spec.tbl
            );
            conn.prepare(&sql)
                .unwrap_or_else(|e| panic!("{} spec does not match schema: {e}", spec.tbl));
        }
    }

    #[test]
    fn round_trips_a_row_through_collect_and_apply() {
        let source = db();
        {
            let conn = source.0.lock().unwrap();
            conn.execute(
                "INSERT INTO seeds (id, title, notes, color, list, tags, important, sort, routine, created_at,
                     date, time, end_date, end_time, repeat, track, reminders, updated_at, deleted)
                 VALUES ('s1', 'Run', '', 'green', '', '[]', 0, 0, '', '2026-07-01',
                     '2026-07-01', '07:30', NULL, NULL, '{\"type\":\"every\",\"n\":1,\"unit\":\"day\"}',
                     '{\"kind\":\"check\"}', '[0]', 500, 0)",
                [],
            )
            .unwrap();
        }
        let changes = {
            let conn = source.0.lock().unwrap();
            collect(&conn, 0).unwrap()
        };
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].tbl, "seeds");
        assert_eq!(changes[0].pk, "s1");

        let target = db();
        let spec = TABLES.iter().find(|s| s.tbl == "seeds").unwrap();
        {
            let conn = target.0.lock().unwrap();
            assert!(apply_one(&conn, spec, &changes[0]).unwrap());
            let (title, time, track): (String, Option<String>, String) = conn
                .query_row(
                    "SELECT title, time, track FROM seeds WHERE id = 's1'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap();
            assert_eq!(title, "Run");
            assert_eq!(time.as_deref(), Some("07:30"));
            assert_eq!(track, r#"{"kind":"check"}"#);
        }
    }

    /// A composite-key table has to survive the join/split, or completions
    /// would collide across dates.
    #[test]
    fn composite_primary_key_round_trips() {
        let source = db();
        {
            let conn = source.0.lock().unwrap();
            conn.execute(
                "INSERT INTO done (seed_id, date, value, updated_at, deleted)
                 VALUES ('s1', '2026-07-20', 2.5, 400, 0)",
                [],
            )
            .unwrap();
        }
        let changes = {
            let conn = source.0.lock().unwrap();
            collect(&conn, 0).unwrap()
        };
        let c = changes.iter().find(|c| c.tbl == "done").unwrap();
        assert_eq!(c.pk, format!("s1{PK_SEP}2026-07-20"));

        let target = db();
        let spec = TABLES.iter().find(|s| s.tbl == "done").unwrap();
        let conn = target.0.lock().unwrap();
        assert!(apply_one(&conn, spec, c).unwrap());
        let v: f64 = conn
            .query_row(
                "SELECT value FROM done WHERE seed_id='s1' AND date='2026-07-20'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(v, 2.5);
    }

    fn seed_payload(title: &str) -> serde_json::Value {
        serde_json::json!({
            "title": title, "notes": "", "color": "", "list": "", "tags": "[]",
            "important": 0, "sort": 0, "routine": "", "created_at": "2026-07-01",
            "date": "2026-07-01", "time": null, "end_date": null, "end_time": null,
            "repeat": "{\"type\":\"none\"}", "track": "", "reminders": "[]"
        })
    }

    /// The whole point of the merge rule: an older remote edit must not win.
    #[test]
    fn stale_incoming_row_does_not_clobber_newer_local() {
        let d = db();
        let conn = d.0.lock().unwrap();
        conn.execute(
            "INSERT INTO seeds (id, title, created_at, date, updated_at, deleted)
             VALUES ('e1', 'Local wins', '2026-07-01', '2026-07-01', 900, 0)",
            [],
        )
        .unwrap();

        let spec = TABLES.iter().find(|s| s.tbl == "seeds").unwrap();
        let stale = Change {
            tbl: "seeds".into(),
            pk: "e1".into(),
            payload: seed_payload("Remote loses"),
            updated_at: 800,
            deleted: false,
            seq: 0,
        };
        assert!(apply_one(&conn, spec, &stale).unwrap());
        let title: String = conn
            .query_row("SELECT title FROM seeds WHERE id='e1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(title, "Local wins");

        let fresh = Change {
            updated_at: 1000,
            ..stale
        };
        assert!(apply_one(&conn, spec, &fresh).unwrap());
        let title: String = conn
            .query_row("SELECT title FROM seeds WHERE id='e1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(title, "Remote loses");
    }

    /// A tombstone must propagate, not resurrect the row.
    #[test]
    fn deletion_propagates_as_a_tombstone() {
        let d = db();
        let conn = d.0.lock().unwrap();
        conn.execute(
            "INSERT INTO seeds (id, title, created_at, updated_at, deleted)
             VALUES ('t1', 'Buy milk', '2026-07-01', 100, 0)",
            [],
        )
        .unwrap();
        let spec = TABLES.iter().find(|s| s.tbl == "seeds").unwrap();
        let del = Change {
            tbl: "seeds".into(),
            pk: "t1".into(),
            payload: seed_payload("Buy milk"),
            updated_at: 200,
            deleted: true,
            seq: 0,
        };
        assert!(apply_one(&conn, spec, &del).unwrap());
        let deleted: i64 = conn
            .query_row("SELECT deleted FROM seeds WHERE id='t1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(deleted, 1);
    }

    /// End-to-end against a live `albas-sync`. Ignored by default because it
    /// needs a server; run it with:
    ///
    ///   ALBAS_SYNC_TEST_URL=http://127.0.0.1:8799/sync \
    ///   ALBAS_SYNC_TEST_TOKEN=… cargo test --lib -- --ignored --nocapture
    ///
    /// Point it at a *throwaway* database — it writes rows.
    #[test]
    #[ignore]
    fn two_devices_converge_through_a_live_server() {
        let (Ok(url), Ok(token)) = (
            std::env::var("ALBAS_SYNC_TEST_URL"),
            std::env::var("ALBAS_SYNC_TEST_TOKEN"),
        ) else {
            panic!("set ALBAS_SYNC_TEST_URL and ALBAS_SYNC_TEST_TOKEN");
        };
        let configure = |d: &Db| {
            {
                let conn = d.0.lock().unwrap();
                db::write_setting(&conn, URL_SETTING, &url).unwrap();
            }
            crate::token_store::set(d, &token).unwrap();
        };

        let id = format!("e2e-{}", now_ms());
        let a = db();
        let b = db();
        configure(&a);
        configure(&b);

        // Device A creates a to-do and pushes it.
        {
            let conn = a.0.lock().unwrap();
            conn.execute(
                "INSERT INTO seeds (id, title, created_at, date, repeat, track, updated_at, deleted)
                 VALUES (?1, 'Stretch', '2026-07-27', '2026-07-27',
                     '{\"type\":\"every\",\"n\":1,\"unit\":\"day\"}', '{\"kind\":\"check\"}', ?2, 0)",
                rusqlite::params![id, now_ms()],
            )
            .unwrap();
        }
        let out = run(&a).expect("device A sync");
        assert!(out.pushed >= 1, "A should have pushed its new row");

        // Device B pulls it.
        let out = run(&b).expect("device B sync");
        assert!(out.pulled >= 1, "B should have received A's row");
        {
            let conn = b.0.lock().unwrap();
            let name: String = conn
                .query_row("SELECT title FROM seeds WHERE id = ?1", [&id], |r| r.get(0))
                .expect("row should have landed on B");
            assert_eq!(name, "Stretch");
        }

        // B renames it and pushes; A picks the change up rather than keeping its own.
        {
            let conn = b.0.lock().unwrap();
            conn.execute(
                "UPDATE seeds SET title = 'Stretch 10m', updated_at = ?2 WHERE id = ?1",
                rusqlite::params![id, now_ms() + 1],
            )
            .unwrap();
        }
        run(&b).expect("device B second sync");
        run(&a).expect("device A second sync");
        {
            let conn = a.0.lock().unwrap();
            let name: String = conn
                .query_row("SELECT title FROM seeds WHERE id = ?1", [&id], |r| r.get(0))
                .unwrap();
            assert_eq!(name, "Stretch 10m", "A should have taken B's newer edit");
        }

        // A deletes it; the tombstone reaches B.
        {
            let conn = a.0.lock().unwrap();
            conn.execute(
                "UPDATE seeds SET deleted = 1, updated_at = ?2 WHERE id = ?1",
                rusqlite::params![id, now_ms() + 2],
            )
            .unwrap();
        }
        run(&a).expect("device A third sync");
        run(&b).expect("device B third sync");
        {
            let conn = b.0.lock().unwrap();
            let deleted: i64 = conn
                .query_row("SELECT deleted FROM seeds WHERE id = ?1", [&id], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(deleted, 1, "deletion should have propagated to B");
        }
    }

    /// The shared cache is pull-only: listing it in TABLES would push other
    /// people's rows back to the server under our account.
    #[test]
    fn shared_rows_is_never_pushed() {
        assert!(TABLES.iter().all(|s| s.tbl != "shared_rows"));
    }

    fn shared_change(tbl: &str, pk: &str, deleted: bool) -> SharedChange {
        SharedChange {
            from: "sarah".into(),
            tbl: tbl.into(),
            pk: pk.into(),
            payload: serde_json::json!({ "title": "x" }),
            updated_at: 1,
            deleted,
        }
    }

    fn shared_pks(conn: &Connection) -> Vec<String> {
        let mut stmt = conn
            .prepare("SELECT pk FROM shared_rows ORDER BY pk")
            .unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<String>>>()
            .unwrap()
    }

    #[test]
    fn shared_stream_applies_tombstones() {
        let d = db();
        let conn = d.0.lock().unwrap();
        let changed = apply_shared(
            &conn,
            &[
                shared_change("events", "e1", false),
                shared_change("habits", "h1", false),
            ],
            1,
            1,
        )
        .unwrap();
        assert!(changed);
        assert_eq!(shared_pks(&conn), vec!["e1", "h1"]);

        let changed = apply_shared(&conn, &[shared_change("events", "e1", true)], 1, 1).unwrap();
        assert!(changed);
        assert_eq!(shared_pks(&conn), vec!["h1"]);

        let changed = apply_shared(&conn, &[], 1, 1).unwrap();
        assert!(
            !changed,
            "an empty incremental pull must not trigger a UI refresh"
        );
    }

    /// A grant-revision change wipes the cache before applying the snapshot,
    /// so revoked rows can't linger.
    #[test]
    fn grant_rev_change_wipes_the_cache() {
        let d = db();
        let conn = d.0.lock().unwrap();
        apply_shared(&conn, &[shared_change("events", "e1", false)], 1, 1).unwrap();
        let changed = apply_shared(&conn, &[shared_change("events", "e2", false)], 2, 1).unwrap();
        assert!(changed);
        assert_eq!(
            shared_pks(&conn),
            vec!["e2"],
            "e1 was revoked with the old grant"
        );

        // Full revoke: rev bumps, snapshot is empty, cache must drain and the
        // change must still be reported so the UI refreshes.
        let changed = apply_shared(&conn, &[], 3, 2).unwrap();
        assert!(changed);
        assert!(shared_pks(&conn).is_empty());
    }

    /// A row from a build with an extra column is reported, not half-applied.
    /// A row this build cannot apply must not be skipped past: the watermark
    /// parks just before it so the upgraded build pulls it again.
    #[test]
    fn skipped_row_holds_the_pull_watermark() {
        let d = db();
        let mut guard = d.0.lock().unwrap();
        let tx = guard.transaction().unwrap();
        let ok = |pk: &str, seq: i64| Change {
            tbl: "seeds".into(),
            pk: pk.into(),
            payload: seed_payload("t"),
            updated_at: 100,
            deleted: false,
            seq,
        };
        let newer_schema = Change {
            tbl: "seeds".into(),
            pk: "t-new".into(),
            payload: serde_json::json!({ "title": "from a newer build" }),
            updated_at: 100,
            deleted: false,
            seq: 42,
        };
        let res = SyncRes {
            seq: 50,
            changes: vec![ok("a", 40), newer_schema, ok("b", 45)],
            shared: vec![],
            shared_seq: 50,
            grant_rev: 0,
        };
        let m = merge(&tx, &res, 0).unwrap();
        assert_eq!((m.applied, m.skipped), (2, 1));
        assert_eq!(m.pull_seq, 41, "watermark parks before the skipped row");

        // A server that sends no per-row seq gives nothing to hold on to.
        let mut unnumbered = SyncRes {
            seq: 60,
            changes: vec![ok("c", 0)],
            shared: vec![],
            shared_seq: 60,
            grant_rev: 0,
        };
        unnumbered.changes[0].payload = serde_json::json!({ "title": "partial" });
        let m = merge(&tx, &unnumbered, 0).unwrap();
        assert_eq!((m.skipped, m.pull_seq), (1, 60));
    }

    /// The server still holds every pre-v10 row under its old table name.
    /// Those are neither applied nor skipped-and-parked: the watermark walks
    /// past them, or a v10 device would re-pull the old history forever.
    #[test]
    fn legacy_table_rows_advance_the_watermark() {
        let d = db();
        let mut guard = d.0.lock().unwrap();
        let tx = guard.transaction().unwrap();
        let legacy = |tbl: &str, seq: i64| Change {
            tbl: tbl.into(),
            pk: "x".into(),
            payload: serde_json::json!({ "name": "old" }),
            updated_at: 100,
            deleted: false,
            seq,
        };
        let res = SyncRes {
            seq: 50,
            changes: vec![
                legacy("habits", 40),
                legacy("categories", 41),
                Change {
                    tbl: "seeds".into(),
                    pk: "s".into(),
                    payload: seed_payload("new"),
                    updated_at: 100,
                    deleted: false,
                    seq: 45,
                },
            ],
            shared: vec![],
            shared_seq: 50,
            grant_rev: 0,
        };
        let m = merge(&tx, &res, 0).unwrap();
        assert_eq!((m.applied, m.skipped, m.pull_seq), (3, 0, 50));
        let n: i64 = tx
            .query_row("SELECT COUNT(*) FROM seeds", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn payload_missing_a_column_is_skipped() {
        let d = db();
        let conn = d.0.lock().unwrap();
        let spec = TABLES.iter().find(|s| s.tbl == "seeds").unwrap();
        let partial = Change {
            tbl: "seeds".into(),
            pk: "t2".into(),
            payload: serde_json::json!({ "title": "No other columns" }),
            updated_at: 300,
            deleted: false,
            seq: 0,
        };
        assert!(!apply_one(&conn, spec, &partial).unwrap());
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM seeds WHERE id='t2'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
    }
}
