use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub struct Db(pub Mutex<Connection>);

/// updated_at/deleted never leave Rust: they exist for sync (`sync.rs` pushes
/// by `updated_at` and tombstones by `deleted`), and the frontend only ever
/// sees live rows.
const SCHEMA_META: &str = "
CREATE TABLE IF NOT EXISTS meta (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
";

/// v5 addition (device sync sharing): a read-only cache of rows other accounts
/// shared with this one. Filled by `sync.rs` from the server's `shared` stream,
/// never pushed (deliberately absent from `sync::TABLES`), and parsed into
/// typed objects on the frontend (`sharedLogic.ts`). `owner` is the sharing
/// account's name; `pk` is the server's opaque key (composite keys joined with
/// U+0001, as in `sync.rs`).
const SCHEMA_V5: &str = "
CREATE TABLE IF NOT EXISTS shared_rows (
  owner TEXT NOT NULL,
  tbl TEXT NOT NULL,
  pk TEXT NOT NULL,
  payload TEXT NOT NULL,
  updated_at INTEGER NOT NULL,
  deleted INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (owner, tbl, pk)
);
";

/// v10 (seeds): to-dos, habits and events are one table. `color` is a named
/// key ('' = inherit from the last tag, else grey), `list` a list id ('' =
/// unfiled), `tags` a JSON array of tag ids, `repeat`/`reminders` JSON, and
/// `track` the JSON doable rule ('' = not doable, i.e. an event). `done` holds
/// one row per completed occurrence. The pre-v10 tables (`tasks`, `habits`,
/// `habit_completions`, `events`, `periods`, `categories`) stay in an upgraded
/// file untouched — never dropped — but nothing reads or syncs them.
const SCHEMA_V10: &str = "
CREATE TABLE IF NOT EXISTS seeds (
  id TEXT PRIMARY KEY,
  title TEXT NOT NULL,
  notes TEXT NOT NULL DEFAULT '',
  color TEXT NOT NULL DEFAULT '',
  list TEXT NOT NULL DEFAULT '',
  tags TEXT NOT NULL DEFAULT '[]',
  important INTEGER NOT NULL DEFAULT 0,
  sort INTEGER NOT NULL DEFAULT 0,
  routine TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL,
  date TEXT,
  time TEXT,
  end_date TEXT,
  end_time TEXT,
  repeat TEXT NOT NULL DEFAULT '{\"type\":\"none\"}',
  track TEXT NOT NULL DEFAULT '',
  reminders TEXT NOT NULL DEFAULT '[]',
  updated_at INTEGER NOT NULL,
  deleted INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS done (
  seed_id TEXT NOT NULL,
  date TEXT NOT NULL,
  value REAL NOT NULL,
  updated_at INTEGER NOT NULL,
  deleted INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (seed_id, date)
);
CREATE TABLE IF NOT EXISTS lists (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  sort INTEGER NOT NULL DEFAULT 0,
  updated_at INTEGER NOT NULL,
  deleted INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS tags (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  color TEXT NOT NULL DEFAULT 'grey',
  icon TEXT NOT NULL DEFAULT '',
  sort INTEGER NOT NULL DEFAULT 0,
  keywords TEXT NOT NULL DEFAULT '',
  updated_at INTEGER NOT NULL,
  deleted INTEGER NOT NULL DEFAULT 0
);
";

const CURRENT_VERSION: i64 = 11;

/// The full current schema, for tests that need a throwaway in-memory DB.
#[cfg(test)]
pub fn test_schema() -> String {
    format!("{SCHEMA_META}{SCHEMA_V5}{SCHEMA_V10}")
}

pub fn open(path: &std::path::Path) -> rusqlite::Result<Connection> {
    let mut conn = Connection::open(path)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let tx = conn.transaction()?;
    if version < 1 {
        tx.execute_batch(SCHEMA_META)?;
        tx.execute_batch(SCHEMA_V5)?;
        tx.execute_batch(SCHEMA_V10)?;
    } else if version < 10 {
        // The pre-v10 ladder (tasks/habits/events → seeds) shipped in 1.11 and
        // was retired in 1.14 once every device had crossed it.
        return Err(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FORMAT),
            Some(format!(
                "This database is schema v{version}, older than Albas 1.11; open it with Albas 1.13 first."
            )),
        ));
    } else if version < 11 {
        // v11: tag keywords. The bump re-pushes every tag, so no server row
        // lacks the column (a pull would read one as a newer schema and park).
        tx.execute_batch("ALTER TABLE tags ADD COLUMN keywords TEXT NOT NULL DEFAULT '';")?;
        tx.execute("UPDATE tags SET updated_at = ?1", params![now_ms()])?;
    }
    tx.pragma_update(None, "user_version", CURRENT_VERSION)?;
    tx.commit()?;
    repoint_default_server(&conn)?;
    Ok(conn)
}

/// Endpoints this build has shipped as its default, oldest first, each paired
/// with nothing but its own string — a device that was signed in when one of
/// these was current has it *stored* in `__sync_url`, and a stored value always
/// beats `sync::DEFAULT_URL`. Without this, moving the server would leave every
/// existing install quietly syncing to a host that no longer answers, with no
/// error to explain it and no clue that the Server field needed retyping.
///
/// Only an untouched former default is rewritten. Anyone self-hosting has a URL
/// that appears nowhere in this list, so their setting is left alone.
const SUPERSEDED_URLS: &[&str] = &["https://albas-api.danni-dev.com/sync"];

/// Runs once per former default, flagged so a person who deliberately types an
/// old URL back in doesn't have it taken away again on the next launch.
///
/// The second sweep is unflagged and unconditional, and deliberately so: since
/// `check_url` dropped its loopback exemption there is no longer any `http://`
/// URL the app will accept, so a stored one cannot have been typed back in on
/// purpose — it can only be a leftover from local testing, sitting in front of
/// `DEFAULT_URL` and syncing to a machine that isn't listening.
fn repoint_default_server(conn: &Connection) -> rusqlite::Result<()> {
    for old in SUPERSEDED_URLS {
        let flag = format!("repointed:{old}");
        if read_meta(conn, &flag).is_some() {
            continue;
        }
        if read_setting(conn, crate::sync::URL_SETTING).as_deref() == Some(*old) {
            write_setting(conn, crate::sync::URL_SETTING, crate::sync::DEFAULT_URL)?;
        }
        write_meta(conn, &flag, "1")?;
    }
    if let Some(stored) = read_setting(conn, crate::sync::URL_SETTING)
        && crate::sync::check_url(&stored).is_err()
    {
        write_setting(conn, crate::sync::URL_SETTING, crate::sync::DEFAULT_URL)?;
    }
    Ok(())
}

/// User preferences live in `meta` under this prefix so they can't collide with
/// internal bookkeeping keys like the sync watermarks.
const SETTING_PREFIX: &str = "setting:";
/// Where `token_store.rs` keeps the real bearer token on mobile (no keyring
/// there). Never handed to the WebView: `load_state` filters it out and
/// `set_setting` refuses it, so the token only ever moves through
/// `token_store::{get,set,clear}`.
pub(crate) const TOKEN_SECRET_SETTING: &str = "__sync_token_secret";

/// Unprefixed `meta` access, for bookkeeping the frontend never sees — the
/// sync watermarks. Settings go through the prefixed pair below.
pub fn read_meta(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", params![key], |r| {
        r.get::<_, String>(0)
    })
    .ok()
}

pub fn write_meta(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = ?2",
        params![key, value],
    )?;
    Ok(())
}

pub fn read_setting(conn: &Connection, key: &str) -> Option<String> {
    read_meta(conn, &format!("{SETTING_PREFIX}{key}"))
}

pub fn write_setting(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    write_meta(conn, &format!("{SETTING_PREFIX}{key}"), value)
}

#[tauri::command]
pub fn set_setting(db: tauri::State<Db>, key: String, value: String) -> Result<(), String> {
    // The token secret and the signed-in marker belong to `token_store.rs`;
    // a frontend write to either would desynchronise them from the keyring.
    if key == TOKEN_SECRET_SETTING || key == crate::token_store::MARKER_SETTING {
        return Err(format!(
            "{key} is managed by the app and cannot be set directly."
        ));
    }
    with_db(&db, |conn| write_setting(conn, &key, &value))
}

pub(crate) fn with_db<T>(
    db: &Db,
    f: impl FnOnce(&mut Connection) -> rusqlite::Result<T>,
) -> Result<T, String> {
    let mut conn = db.0.lock().map_err(err)?;
    f(&mut conn).map_err(err)
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub(crate) fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

// --- rows -------------------------------------------------------------------

/// One thing on the timeline. `color`/`track` are `None`/`Null` where the
/// column holds '' (see `SCHEMA_V10`); `tags`, `repeat`, `reminders` are the
/// JSON the frontend wrote, passed through untouched.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Seed {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub list: String,
    pub tags: serde_json::Value,
    #[serde(default)]
    pub important: bool,
    #[serde(default)]
    pub sort: i64,
    #[serde(default)]
    pub routine: String,
    pub created_at: String,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub time: Option<String>,
    #[serde(default)]
    pub end_date: Option<String>,
    #[serde(default)]
    pub end_time: Option<String>,
    pub repeat: serde_json::Value,
    #[serde(default)]
    pub track: serde_json::Value,
    pub reminders: serde_json::Value,
    #[serde(default)]
    pub done: HashMap<String, f64>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct List {
    pub id: String,
    pub name: String,
    pub sort: i64,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tag {
    pub id: String,
    pub name: String,
    pub color: String,
    pub icon: String,
    pub sort: i64,
    #[serde(default)]
    pub keywords: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppData {
    pub seeds: Vec<Seed>,
    pub lists: Vec<List>,
    pub tags: Vec<Tag>,
    pub settings: HashMap<String, String>,
}

fn parse_json(s: String) -> serde_json::Value {
    serde_json::from_str(&s).unwrap_or(serde_json::Value::Null)
}

/// `track` column ↔ JSON: '' is "not doable", which the frontend sees as null.
fn track_col(v: &serde_json::Value) -> String {
    if v.is_null() {
        String::new()
    } else {
        v.to_string()
    }
}

pub(crate) fn load_state_inner(conn: &Connection) -> rusqlite::Result<AppData> {
    let mut done: HashMap<String, HashMap<String, f64>> = HashMap::new();
    conn.prepare("SELECT seed_id, date, value FROM done WHERE deleted = 0 AND value > 0")?
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, f64>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .for_each(|(seed_id, date, value)| {
            done.entry(seed_id).or_default().insert(date, value);
        });

    let seeds = conn
        .prepare(
            "SELECT id, title, notes, color, list, tags, important, sort, routine, created_at,
                    date, time, end_date, end_time, repeat, track, reminders
             FROM seeds WHERE deleted = 0",
        )?
        .query_map([], |r| {
            let color: String = r.get(3)?;
            let track: String = r.get(15)?;
            Ok(Seed {
                id: r.get(0)?,
                title: r.get(1)?,
                notes: r.get(2)?,
                color: (!color.is_empty()).then_some(color),
                list: r.get(4)?,
                tags: parse_json(r.get(5)?),
                important: r.get::<_, i64>(6)? != 0,
                sort: r.get(7)?,
                routine: r.get(8)?,
                created_at: r.get(9)?,
                date: r.get(10)?,
                time: r.get(11)?,
                end_date: r.get(12)?,
                end_time: r.get(13)?,
                repeat: parse_json(r.get(14)?),
                track: if track.is_empty() {
                    serde_json::Value::Null
                } else {
                    parse_json(track)
                },
                reminders: parse_json(r.get(16)?),
                done: HashMap::new(),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .map(|mut s| {
            s.done = done.remove(&s.id).unwrap_or_default();
            s
        })
        .collect();

    let lists = conn
        .prepare("SELECT id, name, sort FROM lists WHERE deleted = 0")?
        .query_map([], |r| {
            Ok(List {
                id: r.get(0)?,
                name: r.get(1)?,
                sort: r.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let tags = conn
        .prepare("SELECT id, name, color, icon, sort, keywords FROM tags WHERE deleted = 0")?
        .query_map([], |r| {
            Ok(Tag {
                id: r.get(0)?,
                name: r.get(1)?,
                color: r.get(2)?,
                icon: r.get(3)?,
                sort: r.get(4)?,
                keywords: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let settings = conn
        .prepare("SELECT key, value FROM meta WHERE key LIKE 'setting:%' AND key != ?1")?
        .query_map([format!("{SETTING_PREFIX}{TOKEN_SECRET_SETTING}")], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .map(|(k, v)| (k[SETTING_PREFIX.len()..].to_string(), v))
        .collect();

    Ok(AppData {
        seeds,
        lists,
        tags,
        settings,
    })
}

/// `PRAGMA data_version` as of the last `load_state`. SQLite bumps it only
/// for commits made by *other* connections — i.e. `albas mcp` (`mcp.rs`).
static LOADED_VERSION: AtomicI64 = AtomicI64::new(0);

fn data_version(conn: &Connection) -> rusqlite::Result<i64> {
    conn.pragma_query_value(None, "data_version", |r| r.get(0))
}

#[tauri::command]
pub fn load_state(db: tauri::State<Db>) -> Result<AppData, String> {
    with_db(&db, |conn| {
        LOADED_VERSION.store(data_version(conn)?, Ordering::Relaxed);
        load_state_inner(conn)
    })
}

/// Whether another process wrote the database since the last `load_state`,
/// so the frontend should reload (checked when the window regains focus).
#[tauri::command]
pub fn external_changes(db: tauri::State<Db>) -> Result<bool, String> {
    with_db(&db, |conn| {
        Ok(data_version(conn)? != LOADED_VERSION.load(Ordering::Relaxed))
    })
}

fn upsert_seed(conn: &Connection, s: &Seed) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO seeds (id, title, notes, color, list, tags, important, sort, routine, created_at,
             date, time, end_date, end_time, repeat, track, reminders, updated_at, deleted)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, 0)
         ON CONFLICT(id) DO UPDATE SET title=?2, notes=?3, color=?4, list=?5, tags=?6, important=?7,
             sort=?8, routine=?9, created_at=?10, date=?11, time=?12, end_date=?13, end_time=?14,
             repeat=?15, track=?16, reminders=?17, updated_at=?18, deleted=0",
        params![
            s.id,
            s.title,
            s.notes,
            s.color.clone().unwrap_or_default(),
            s.list,
            s.tags.to_string(),
            s.important as i64,
            s.sort,
            s.routine,
            s.created_at,
            s.date,
            s.time,
            s.end_date,
            s.end_time,
            s.repeat.to_string(),
            track_col(&s.track),
            s.reminders.to_string(),
            now_ms()
        ],
    )?;
    Ok(())
}

fn upsert_done(conn: &Connection, seed_id: &str, date: &str, value: f64) -> rusqlite::Result<()> {
    // value <= 0 tombstones the row instead of deleting it, so sync can propagate the clear
    conn.execute(
        "INSERT INTO done (seed_id, date, value, updated_at, deleted)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(seed_id, date) DO UPDATE SET value=?3, updated_at=?4, deleted=?5",
        params![
            seed_id,
            date,
            value.max(0.0),
            now_ms(),
            (value <= 0.0) as i64
        ],
    )?;
    Ok(())
}

fn tombstone(conn: &Connection, table: &str, id: &str) -> rusqlite::Result<()> {
    // table is always a compile-time constant from the commands below
    conn.execute(
        &format!("UPDATE {table} SET deleted = 1, updated_at = ?1 WHERE id = ?2"),
        params![now_ms(), id],
    )?;
    Ok(())
}

/// Settings › Danger zone: tombstone every live seed of one kind — the same
/// three filters the views use (`track` empty = event; otherwise `repeat`
/// none = to-do, else habit). Done rows go with their seeds, in one
/// transaction with one `updated_at`, so the push after this carries the
/// whole wipe as one batch of tombstones and other devices delete the same rows.
fn wipe_seeds(conn: &mut Connection, kind: &str) -> Result<(), String> {
    let filter = match kind {
        "events" => "track = ''",
        "todos" => "track != '' AND json_extract(repeat, '$.type') = 'none'",
        "habits" => "track != '' AND json_extract(repeat, '$.type') != 'none'",
        other => return Err(format!("unknown seed kind {other:?}")),
    };
    let tx = conn.transaction().map_err(err)?;
    let now = now_ms();
    tx.execute(
        &format!(
            "UPDATE done SET deleted = 1, updated_at = ?1
             WHERE deleted = 0 AND seed_id IN (SELECT id FROM seeds WHERE deleted = 0 AND {filter})"
        ),
        params![now],
    )
    .map_err(err)?;
    tx.execute(
        &format!("UPDATE seeds SET deleted = 1, updated_at = ?1 WHERE deleted = 0 AND {filter}"),
        params![now],
    )
    .map_err(err)?;
    tx.commit().map_err(err)
}

#[tauri::command]
pub fn delete_all(db: tauri::State<Db>, kind: String) -> Result<(), String> {
    wipe_seeds(&mut *db.0.lock().map_err(err)?, &kind)
}

#[tauri::command]
pub fn save_seed(db: tauri::State<Db>, seed: Seed) -> Result<(), String> {
    with_db(&db, |c| upsert_seed(c, &seed))
}

#[tauri::command]
pub fn delete_seed(db: tauri::State<Db>, id: String) -> Result<(), String> {
    with_db(&db, |c| tombstone(c, "seeds", &id))
}

#[tauri::command]
pub fn set_done(
    db: tauri::State<Db>,
    seed_id: String,
    date: String,
    value: f64,
) -> Result<(), String> {
    with_db(&db, |c| upsert_done(c, &seed_id, &date, value))
}

#[tauri::command]
pub fn save_list(db: tauri::State<Db>, list: List) -> Result<(), String> {
    with_db(&db, |c| {
        c.execute(
            "INSERT INTO lists (id, name, sort, updated_at, deleted) VALUES (?1, ?2, ?3, ?4, 0)
             ON CONFLICT(id) DO UPDATE SET name=?2, sort=?3, updated_at=?4, deleted=0",
            params![list.id, list.name, list.sort, now_ms()],
        )?;
        Ok(())
    })
}

#[tauri::command]
pub fn delete_list(db: tauri::State<Db>, id: String) -> Result<(), String> {
    with_db(&db, |c| tombstone(c, "lists", &id))
}

#[tauri::command]
pub fn save_tag(db: tauri::State<Db>, tag: Tag) -> Result<(), String> {
    with_db(&db, |c| {
        c.execute(
            "INSERT INTO tags (id, name, color, icon, sort, keywords, updated_at, deleted) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)
             ON CONFLICT(id) DO UPDATE SET name=?2, color=?3, icon=?4, sort=?5, keywords=?6, updated_at=?7, deleted=0",
            params![tag.id, tag.name, tag.color, tag.icon, tag.sort, tag.keywords, now_ms()],
        )?;
        Ok(())
    })
}

#[tauri::command]
pub fn delete_tag(db: tauri::State<Db>, id: String) -> Result<(), String> {
    with_db(&db, |c| tombstone(c, "tags", &id))
}

/// One raw row another account shared with this one. The payload is the
/// column-name → value object the server relayed; the frontend
/// (`sharedLogic.ts`) turns it into typed seeds, lists and tags.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedRow {
    pub owner: String,
    pub tbl: String,
    pub pk: String,
    pub payload: serde_json::Value,
}

#[tauri::command]
pub fn load_shared(db: tauri::State<Db>) -> Result<Vec<SharedRow>, String> {
    with_db(&db, |conn| {
        let mut stmt =
            conn.prepare("SELECT owner, tbl, pk, payload FROM shared_rows WHERE deleted = 0")?;
        stmt.query_map([], |r| {
            Ok(SharedRow {
                owner: r.get(0)?,
                tbl: r.get(1)?,
                pk: r.get(2)?,
                payload: serde_json::from_str(&r.get::<_, String>(3)?)
                    .unwrap_or(serde_json::Value::Null),
            })
        })?
        .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(&test_schema()).unwrap();
        conn.execute_batch(
            "INSERT INTO seeds (id, title, created_at, repeat, track, updated_at)
             VALUES ('t1', 'task', '2026-01-01', '{\"type\":\"none\"}', '{\"kind\":\"check\"}', 1),
                    ('h1', 'habit', '2026-01-01', '{\"type\":\"every\",\"n\":1,\"unit\":\"day\"}', '{\"kind\":\"check\"}', 1),
                    ('e1', 'event', '2026-01-01', '{\"type\":\"none\"}', '', 1);
             INSERT INTO done (seed_id, date, value, updated_at)
             VALUES ('t1', '2026-01-02', 1, 1), ('h1', '2026-01-02', 1, 1);",
        )
        .unwrap();
        conn
    }

    fn live(conn: &Connection, table: &str, id_col: &str) -> Vec<String> {
        let mut st = conn
            .prepare(&format!(
                "SELECT {id_col} FROM {table} WHERE deleted = 0 ORDER BY 1"
            ))
            .unwrap();
        st.query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    #[test]
    fn wipe_todos_leaves_habits() {
        let mut c = conn();
        wipe_seeds(&mut c, "todos").unwrap();
        assert_eq!(live(&c, "seeds", "id"), ["e1", "h1"]);
        assert_eq!(live(&c, "done", "seed_id"), ["h1"]);
        // A tombstone is a newer write: it must outrank the row it replaces.
        let ts: i64 = c
            .query_row("SELECT updated_at FROM seeds WHERE id = 't1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(ts > 1);
    }

    #[test]
    fn wipe_habits_leaves_todos() {
        let mut c = conn();
        wipe_seeds(&mut c, "habits").unwrap();
        assert_eq!(live(&c, "seeds", "id"), ["e1", "t1"]);
        assert_eq!(live(&c, "done", "seed_id"), ["t1"]);
    }

    #[test]
    fn wipe_events_leaves_doables() {
        let mut c = conn();
        wipe_seeds(&mut c, "events").unwrap();
        assert_eq!(live(&c, "seeds", "id"), ["h1", "t1"]);
        assert_eq!(live(&c, "done", "seed_id"), ["h1", "t1"]);
    }

    #[test]
    fn wipe_rejects_unknown_kind() {
        assert!(wipe_seeds(&mut conn(), "periods").is_err());
    }

    /// A database file `open()` can be pointed at, deleted with its WAL
    /// sidecars when the test ends.
    struct TempDb(std::path::PathBuf);

    impl TempDb {
        fn new(tag: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("albas-db-test-{}-{tag}.sqlite", std::process::id()));
            for suffix in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
            }
            TempDb(path)
        }
    }

    impl Drop for TempDb {
        fn drop(&mut self) {
            for suffix in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{suffix}", self.0.display()));
            }
        }
    }

    fn columns(conn: &Connection, table: &str) -> Vec<String> {
        conn.prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    fn tables(conn: &Connection) -> Vec<String> {
        conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    fn user_version(conn: &Connection) -> i64 {
        conn.pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap()
    }

    /// Every table a fresh database has must exist in an upgraded one with the
    /// same columns — the CLAUDE.md rule that the schema constants stay at the
    /// current shape and the ladder reproduces it. An upgraded file keeps its
    /// legacy tables on top (never dropped), and column *order* legitimately
    /// differs (`ADD COLUMN` appends); nothing here selects `*` or inserts
    /// positionally.
    fn assert_same_shape(upgraded: &Connection, fresh: &Connection) {
        for table in tables(fresh) {
            assert!(
                tables(upgraded).contains(&table),
                "{table} missing after upgrade"
            );
            let mut have = columns(upgraded, &table);
            let mut want = columns(fresh, &table);
            have.sort();
            want.sort();
            assert_eq!(have, want, "columns of {table}");
        }
    }

    #[test]
    fn fresh_database_is_at_the_current_version() {
        let db = TempDb::new("fresh");
        let c = open(&db.0).unwrap();
        assert_eq!(user_version(&c), CURRENT_VERSION);
        assert_eq!(
            tables(&c),
            ["done", "lists", "meta", "seeds", "shared_rows", "tags"]
        );
        // Reopening neither re-runs an ALTER (which would fail on a duplicate
        // column) nor moves the version.
        drop(c);
        let c = open(&db.0).unwrap();
        assert_eq!(user_version(&c), CURRENT_VERSION);
    }

    /// Below v10 the ladder is gone: refuse clearly rather than open a file whose rows live in tables nothing reads.
    #[test]
    fn a_pre_v10_database_is_refused() {
        let old = TempDb::new("v9");
        {
            let c = Connection::open(&old.0).unwrap();
            c.execute_batch("CREATE TABLE habits (id TEXT PRIMARY KEY); PRAGMA user_version = 9;")
                .unwrap();
        }
        let err = open(&old.0).expect_err("a v9 file must not open");
        assert!(err.to_string().contains("Albas 1.13"), "{err}");
    }

    /// v10 → v11: the tags gain `keywords` and are re-pushed.
    #[test]
    fn a_version_10_database_gains_tag_keywords_and_re_pushes_its_tags() {
        let old = TempDb::new("v10");
        {
            let c = open(&old.0).unwrap();
            c.execute_batch(
                "ALTER TABLE tags DROP COLUMN keywords;
                 INSERT INTO tags (id, name, updated_at) VALUES ('t1', 'Gym', 1);
                 PRAGMA user_version = 10;",
            )
            .unwrap();
        }
        let fresh = TempDb::new("v10-fresh");
        let fresh = open(&fresh.0).unwrap();

        let c = open(&old.0).unwrap();
        assert_eq!(user_version(&c), CURRENT_VERSION);
        assert_same_shape(&c, &fresh);
        let (keywords, updated_at): (String, i64) = c
            .query_row(
                "SELECT keywords, updated_at FROM tags WHERE id = 't1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(keywords, "");
        assert!(updated_at > 1, "the tag is re-pushed with its new column");
    }

    #[test]
    fn save_and_load_round_trip_a_seed() {
        let c = conn();
        let seed = Seed {
            id: "s1".into(),
            title: "Water plants".into(),
            notes: "".into(),
            color: None,
            list: "".into(),
            tags: serde_json::json!(["tg"]),
            important: true,
            sort: 0,
            routine: "".into(),
            created_at: "2026-01-01".into(),
            date: Some("2026-01-04".into()),
            time: None,
            end_date: None,
            end_time: None,
            repeat: serde_json::json!({ "type": "every", "n": 3, "unit": "day", "fromDone": true }),
            track: serde_json::Value::Null,
            reminders: serde_json::json!([]),
            done: HashMap::new(),
        };
        upsert_seed(&c, &seed).unwrap();
        let (color, track, tags): (String, String, String) = c
            .query_row(
                "SELECT color, track, tags FROM seeds WHERE id = 's1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(
            (color.as_str(), track.as_str(), tags.as_str()),
            ("", "", r#"["tg"]"#)
        );
        upsert_done(&c, "s1", "2026-01-04", 1.0).unwrap();
        upsert_done(&c, "s1", "2026-01-04", 0.0).unwrap();
        assert!(live(&c, "done", "seed_id").iter().all(|id| id != "s1"));
    }
}
