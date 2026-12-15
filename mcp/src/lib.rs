//! Albas as an MCP server, minus the transport: JSON-RPC in, JSON-RPC out.
//!
//! Two transports wrap this — `sync-server/src/mcp.rs` (HTTP, an account's
//! server rows) and `src-tauri/src/mcp.rs` (stdio, the desktop SQLite) — and
//! both already speak the same row format: the sync payload, a seed's columns
//! as one JSON object (`src-tauri/src/sync.rs` `collect`). So a [`Store`] is
//! just "read a table's live rows, write one row", and the tools in
//! `tools.rs` own every rule about what a seed's payload means.

mod tools;

use serde_json::{json, Map, Value};

/// One sync payload: every non-key, non-bookkeeping column of a row.
pub type Row = Map<String, Value>;

/// Joins a composite primary key (`done`'s `seed_id`, `date`), as the sync
/// protocol does (`src-tauri/src/sync.rs` `PK_SEP`).
pub const PK_SEP: char = '\u{1}';

/// Where the tools read and write.
pub trait Store {
    /// Every live (non-tombstoned) row of `tbl`, as `(pk, payload)`.
    fn rows(&mut self, tbl: &str) -> Result<Vec<(String, Row)>, String>;
    /// Writes one row stamped with the current time, so it wins
    /// last-write-wins and the next sync carries it; `deleted` tombstones it.
    /// The payload must carry every column of the table.
    fn put(&mut self, tbl: &str, pk: &str, payload: Row, deleted: bool) -> Result<(), String>;
}

/// Newest first; `initialize` echoes the client's version when listed here.
const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26"];

const INSTRUCTIONS: &str = "Albas is the user's calendar, to-do list and habit tracker. \
Every item is an event (on the calendar), a todo (one-off, ticked off) or a habit (repeating, ticked off). \
Dates are YYYY-MM-DD and times HH:MM (24h), both in the user's local time. \
A reminder is minutes before the item's start; an item without a time starts at 09:00 for reminders. \
Call list_items first to see existing items and the user's list and tag names.";

/// Handles one JSON-RPC message. `None` means nothing to send back: a
/// notification, or a response to a request this server never makes.
pub fn handle(store: &mut impl Store, body: &str) -> Option<String> {
    let reply = match serde_json::from_str::<Value>(body) {
        Ok(msg) => dispatch(store, &msg)?,
        Err(_) => error(Value::Null, -32700, "Parse error".into()),
    };
    Some(reply.to_string())
}

fn dispatch(store: &mut impl Store, msg: &Value) -> Option<Value> {
    let method = msg.get("method")?.as_str().unwrap_or("");
    let id = msg.get("id")?.clone();
    let params = msg.get("params").unwrap_or(&Value::Null);
    let result = match method {
        "initialize" => Ok(initialize(params)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools::list() })),
        "tools/call" => tools::call(store, params),
        _ => Err((-32601, format!("Method not found: {method}"))),
    };
    Some(match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, message)) => error(id, code, message),
    })
}

fn error(id: Value, code: i64, message: String) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn initialize(params: &Value) -> Value {
    let asked = params.get("protocolVersion").and_then(Value::as_str);
    let version = VERSIONS
        .iter()
        .find(|v| Some(**v) == asked)
        .unwrap_or(&VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": {} },
        "serverInfo": { "name": "albas", "version": env!("CARGO_PKG_VERSION") },
        "instructions": INSTRUCTIONS,
    })
}

/// Today's date in UTC, `YYYY-MM-DD` (Howard Hinnant's civil-from-days).
pub(crate) fn today_utc() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// A random (v4) UUID, the form the app's `crypto.randomUUID()` gives ids.
pub(crate) fn new_id() -> String {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b).expect("OS randomness unavailable");
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

#[cfg(test)]
pub(crate) mod test_store {
    use super::*;
    use std::collections::BTreeMap;

    /// `(tbl, pk) -> (payload, deleted)`.
    #[derive(Default)]
    pub(crate) struct Mem(pub(crate) BTreeMap<(String, String), (Row, bool)>);

    impl Store for Mem {
        fn rows(&mut self, tbl: &str) -> Result<Vec<(String, Row)>, String> {
            Ok(self
                .0
                .iter()
                .filter(|((t, _), (_, deleted))| t == tbl && !deleted)
                .map(|((_, pk), (p, _))| (pk.clone(), p.clone()))
                .collect())
        }
        fn put(&mut self, tbl: &str, pk: &str, payload: Row, deleted: bool) -> Result<(), String> {
            self.0.insert((tbl.into(), pk.into()), (payload, deleted));
            Ok(())
        }
    }

    pub(crate) fn rpc(store: &mut Mem, method: &str, params: Value) -> Value {
        let msg = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        serde_json::from_str(&handle(store, &msg.to_string()).unwrap()).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::test_store::*;
    use super::*;

    #[test]
    fn initialize_echoes_a_known_version_else_offers_the_newest() {
        let mut s = Mem::default();
        let r = rpc(
            &mut s,
            "initialize",
            json!({ "protocolVersion": "2025-03-26" }),
        );
        assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
        let r = rpc(
            &mut s,
            "initialize",
            json!({ "protocolVersion": "1999-01-01" }),
        );
        assert_eq!(r["result"]["protocolVersion"], VERSIONS[0]);
    }

    #[test]
    fn notifications_get_no_reply_and_bad_json_a_parse_error() {
        let mut s = Mem::default();
        let note = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        assert!(handle(&mut s, &note.to_string()).is_none());
        let r: Value = serde_json::from_str(&handle(&mut s, "{nope").unwrap()).unwrap();
        assert_eq!(r["error"]["code"], -32700);
        assert_eq!(rpc(&mut s, "nope", Value::Null)["error"]["code"], -32601);
    }

    #[test]
    fn today_and_ids_are_well_formed() {
        let d = today_utc();
        assert!(d.len() == 10 && d.starts_with("20"), "{d}");
        let id = new_id();
        assert_eq!((id.len(), &id[14..15]), (36, "4"));
    }
}
