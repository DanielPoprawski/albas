//! `/mcp`: the Streamable HTTP transport for the `albas-mcp` tools, over the
//! calling account's own rows.
//!
//! This is the one place the server reads payloads (see `main.rs`): the tools
//! in `mcp/` know what a seed is, this file only hands them rows and writes
//! their edits through `sync::push_changes` — so an assistant's edit reaches
//! devices on their next sync exactly like another device's would. Stateless:
//! one JSON reply per POST, no session id, no SSE stream.

use albas_mcp::{Row, Store};
use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use rusqlite::{params, Connection, OptionalExtension};
use std::sync::Arc;

use crate::auth::{account_for_token, bearer};
use crate::error::{internal, unauthorized};
use crate::oauth::API;
use crate::sync::{push_changes, Change};
use crate::{now_ms, AppState};

pub(crate) async fn post(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: String,
) -> Response {
    let Some(token) = bearer(&headers).map(str::to_string) else {
        return challenge(&state);
    };
    let handled = state
        .db(move |conn| {
            let Some(account_id) = account_for_token(conn, &token, true) else {
                return Ok(None);
            };
            let tx = conn.transaction().map_err(internal)?;
            let reply = albas_mcp::handle(
                &mut ServerStore {
                    tx: &tx,
                    account_id,
                },
                &body,
            );
            tx.commit().map_err(internal)?;
            Ok(Some(reply))
        })
        .await;
    match handled {
        Err(r) => r.into_response(),
        Ok(None) => challenge(&state),
        Ok(Some(None)) => StatusCode::ACCEPTED.into_response(),
        Ok(Some(Some(json))) => {
            ([(header::CONTENT_TYPE, "application/json")], json).into_response()
        }
    }
}

/// No server-initiated stream is offered (Streamable HTTP lets a server say so).
pub(crate) async fn get() -> StatusCode {
    StatusCode::METHOD_NOT_ALLOWED
}

/// A 401 that tells an MCP client where to start the OAuth flow (RFC 9728).
fn challenge(state: &AppState) -> Response {
    let mut res = unauthorized().into_response();
    if let Some(o) = &state.origin {
        let value = format!(
            r#"Bearer resource_metadata="{o}/.well-known/oauth-protected-resource{API}/mcp""#
        );
        if let Ok(v) = value.parse() {
            res.headers_mut().insert(header::WWW_AUTHENTICATE, v);
        }
    }
    res
}

struct ServerStore<'a> {
    tx: &'a Connection,
    account_id: i64,
}

impl Store for ServerStore<'_> {
    fn rows(&mut self, tbl: &str) -> Result<Vec<(String, Row)>, String> {
        let mut stmt = self
            .tx
            .prepare(
                "SELECT pk, payload FROM rows WHERE account_id = ?1 AND tbl = ?2 AND deleted = 0",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![self.account_id, tbl], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
            .map_err(|e| e.to_string())?;
        Ok(rows
            .into_iter()
            .filter_map(|(pk, payload)| Some((pk, serde_json::from_str(&payload).ok()?)))
            .collect())
    }

    fn put(&mut self, tbl: &str, pk: &str, payload: Row, deleted: bool) -> Result<(), String> {
        // Never behind the stored row: a device whose clock runs fast would
        // otherwise make this edit lose last-write-wins without a word.
        let prev: Option<i64> = self
            .tx
            .query_row(
                "SELECT updated_at FROM rows WHERE account_id = ?1 AND tbl = ?2 AND pk = ?3",
                params![self.account_id, tbl, pk],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let change = Change {
            tbl: tbl.into(),
            pk: pk.into(),
            payload: payload.into(),
            updated_at: now_ms().max(prev.map_or(0, |p| p + 1)),
            deleted,
            seq: 0,
        };
        push_changes(self.tx, self.account_id, &[change]).map_err(|e| e.to_string())?;
        Ok(())
    }
}
