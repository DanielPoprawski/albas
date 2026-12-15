//! `albas mcp`: this desktop app as a local MCP server over stdio, for
//! assistants on the same machine (Claude Desktop, Claude Code, Gemini CLI).
//! Needs no account and no sync server. The tools are the server's `/mcp`
//! ones (`mcp/`), here over this device's SQLite: edits are stamped like the
//! app's own, so the next sync pushes them, and a running app reloads them
//! when its window regains focus (`db::external_changes`).

use albas_mcp::{Row, Store};
use rusqlite::Connection;
use std::io::{BufRead, Write};
use std::process::ExitCode;

use crate::{db, sync};

/// `identifier` in `tauri.conf.json`: Tauri's `app_data_dir` is the platform
/// data dir joined with it (a test below holds the two together).
const IDENTIFIER: &str = "dev.daniel-p.albas";

struct LocalStore<'a>(&'a Connection);

impl Store for LocalStore<'_> {
    fn rows(&mut self, tbl: &str) -> Result<Vec<(String, Row)>, String> {
        let rows = sync::live_rows(self.0, tbl).map_err(db::err)?;
        Ok(rows
            .into_iter()
            .filter_map(|(pk, p)| match p {
                serde_json::Value::Object(m) => Some((pk, m)),
                _ => None,
            })
            .collect())
    }

    fn put(&mut self, tbl: &str, pk: &str, payload: Row, deleted: bool) -> Result<(), String> {
        sync::put_row(self.0, tbl, pk, payload.into(), deleted)
    }
}

/// Reads one JSON-RPC message per line, answers one per line.
pub fn stdio() -> ExitCode {
    let Some(path) = dirs::data_dir().map(|d| d.join(IDENTIFIER).join("albas.db")) else {
        eprintln!("albas mcp: no data directory on this system");
        return ExitCode::FAILURE;
    };
    // Never create one: a fresh file here would be a second, empty Albas.
    if !path.exists() {
        eprintln!(
            "albas mcp: no database at {} — open Albas once first",
            path.display()
        );
        return ExitCode::FAILURE;
    }
    let conn = match db::open(&path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("albas mcp: cannot open {}: {e}", path.display());
            return ExitCode::FAILURE;
        }
    };
    // The app holds its own connection; wait out its writes rather than fail.
    let _ = conn.busy_timeout(std::time::Duration::from_secs(5));
    let mut store = LocalStore(&conn);
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = albas_mcp::handle(&mut store, &line)
            && writeln!(out, "{reply}").and_then(|()| out.flush()).is_err()
        {
            break;
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifier_matches_tauri_conf() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["identifier"], IDENTIFIER);
    }

    /// The tools' payloads are complete for `apply_one`, and what they write
    /// is what the app loads.
    #[test]
    fn tools_round_trip_through_sqlite() {
        let conn = db::open(std::path::Path::new(":memory:")).unwrap();
        let mut store = LocalStore(&conn);
        let call = |store: &mut LocalStore, name: &str, args: serde_json::Value| {
            let msg = serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": { "name": name, "arguments": args } });
            let reply: serde_json::Value =
                serde_json::from_str(&albas_mcp::handle(store, &msg.to_string()).unwrap()).unwrap();
            assert_eq!(reply["result"]["isError"], false, "{reply}");
            serde_json::from_str::<serde_json::Value>(
                reply["result"]["content"][0]["text"].as_str().unwrap(),
            )
            .unwrap()
        };
        let made = call(
            &mut store,
            "create_item",
            serde_json::json!({ "title": "Gym", "kind": "habit", "date": "2026-12-01",
            "repeat": { "type": "every", "n": 1, "unit": "week", "days": [1] }, "reminders": [30] }),
        );
        let id = made["id"].as_str().unwrap();
        call(
            &mut store,
            "complete_item",
            serde_json::json!({ "id": id, "date": "2026-12-07" }),
        );
        let loaded = db::load_state_inner(&conn).unwrap();
        let seed = loaded.seeds.iter().find(|s| s.id == id).unwrap();
        assert_eq!(seed.title, "Gym");
        assert_eq!(seed.reminders, serde_json::json!([30]));
        assert_eq!(seed.done.get("2026-12-07"), Some(&1.0));
        call(&mut store, "delete_item", serde_json::json!({ "id": id }));
        assert!(
            db::load_state_inner(&conn)
                .unwrap()
                .seeds
                .iter()
                .all(|s| s.id != id)
        );
    }
}
