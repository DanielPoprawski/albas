//! OAuth 2.1 for MCP clients (Claude, Gemini, …): just enough of it for a
//! client to sign the user in and come away with an `mcp`-scoped token.
//!
//! The dance: `/mcp`'s 401 points at the protected-resource metadata, which
//! names this server as the authorization server; the client reads that
//! metadata, registers itself (`/oauth/register`, RFC 7591 — public clients,
//! PKCE instead of a secret) and sends the user to `{origin}/authorize`. That
//! is a page of the web site (`web/src/components/auth/Authorize.tsx`): it
//! signs the user in as usual, asks for consent, and on Allow trades its own
//! session for a code at `/oauth/authorize`. `/oauth/token` then swaps code +
//! PKCE verifier for the token.
//!
//! The token is an ordinary `tokens` row labelled `MCP: <client>` with
//! `scope = 'mcp'`: it lists and revokes in Settings › Sessions like any
//! device, and `auth::account_for_token` keeps it off every route but `/mcp`.
//! No refresh tokens: the 90-day sliding expiry applies, and a client that
//! meets a 401 simply runs the flow again.

use axum::{
    extract::{Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Form, Json,
};
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

use crate::auth::{mint_token, random_token, token_hash, Authed};
use crate::error::{internal, Rejection};
use crate::{now_ms, AppState, TtlMap};

/// The public path prefix nginx strips before proxying (`nginx/tls.conf`,
/// `location /api/`): every URL this module hands out carries it.
pub(crate) const API: &str = "/api";
const CODE_TTL_MS: i64 = 10 * 60 * 1000;
/// Registration is unauthenticated (that is the point of RFC 7591), so the
/// table gets a ceiling on top of the rate limit.
const MAX_CLIENTS: i64 = 10_000;

/// An issued authorization code, until `/oauth/token` takes it (once).
pub(crate) struct Code {
    client_id: String,
    redirect_uri: String,
    challenge: String,
    account_id: i64,
}

pub(crate) type Codes = TtlMap<Code>;

fn origin(state: &AppState) -> Result<&str, Rejection> {
    state.origin.as_deref().ok_or((
        StatusCode::NOT_FOUND,
        "OAuth needs ALBAS_SYNC_ORIGIN.".into(),
    ))
}

/// RFC 9728: what `/mcp` is and who issues its tokens.
pub(crate) async fn resource_metadata(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, Rejection> {
    let o = origin(&state)?;
    Ok(Json(json!({
        "resource": format!("{o}{API}/mcp"),
        "authorization_servers": [o],
        "bearer_methods_supported": ["header"],
        "resource_name": "Albas",
    })))
}

/// RFC 8414: where the endpoints are and what they accept.
pub(crate) async fn server_metadata(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, Rejection> {
    let o = origin(&state)?;
    Ok(Json(json!({
        "issuer": o,
        "authorization_endpoint": format!("{o}/authorize"),
        "token_endpoint": format!("{o}{API}/oauth/token"),
        "registration_endpoint": format!("{o}{API}/oauth/register"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none"],
    })))
}

/// An RFC 6749 §5.2 error body, which OAuth clients parse (unlike the plain
/// text every other route answers with).
fn oauth_error(status: StatusCode, error: &str, description: &str) -> Response {
    (
        status,
        Json(json!({ "error": error, "error_description": description })),
    )
        .into_response()
}

/// https anywhere, or plain http to this machine only (CLI clients listen on
/// a loopback port for the redirect). Never a fragment (RFC 6749 §3.1.2).
fn allowed_redirect(uri: &str) -> bool {
    let loopback = ["http://localhost", "http://127.0.0.1", "http://[::1]"]
        .iter()
        .any(|h| {
            uri.strip_prefix(h)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with([':', '/']))
        });
    (uri.starts_with("https://") || loopback) && !uri.contains('#') && uri.len() <= 2000
}

#[derive(Deserialize)]
pub(crate) struct Registration {
    redirect_uris: Vec<String>,
    #[serde(default)]
    client_name: Option<String>,
}

/// RFC 7591 dynamic client registration.
pub(crate) async fn register(
    State(state): State<Arc<AppState>>,
    Json(reg): Json<Registration>,
) -> Response {
    if reg.redirect_uris.is_empty()
        || reg.redirect_uris.len() > 10
        || !reg.redirect_uris.iter().all(|u| allowed_redirect(u))
    {
        return oauth_error(
            StatusCode::BAD_REQUEST,
            "invalid_redirect_uri",
            "Redirect URIs must be https, or http on localhost.",
        );
    }
    let name: String = reg
        .client_name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or("AI assistant")
        .chars()
        .take(100)
        .collect();
    let uris = reg.redirect_uris;
    let saved = state
        .db(move |conn| {
            let n: i64 = conn
                .query_row("SELECT COUNT(*) FROM oauth_clients", [], |r| r.get(0))
                .map_err(internal)?;
            if n >= MAX_CLIENTS {
                return Ok(None);
            }
            let id = random_token();
            conn.execute(
                "INSERT INTO oauth_clients (id, name, redirect_uris, created_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![id, name, json!(uris).to_string(), now_ms()],
            )
            .map_err(internal)?;
            Ok(Some(json!({
                "client_id": id,
                "client_name": name,
                "redirect_uris": uris,
                "token_endpoint_auth_method": "none",
                "grant_types": ["authorization_code"],
                "response_types": ["code"],
            })))
        })
        .await;
    match saved {
        Ok(Some(body)) => (StatusCode::CREATED, Json(body)).into_response(),
        Ok(None) => oauth_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "temporarily_unavailable",
            "Too many registered clients.",
        ),
        Err(r) => r.into_response(),
    }
}

/// The client's name, if `redirect_uri` is one it registered — else `None`,
/// and nobody gets redirected anywhere.
fn client_name(
    conn: &rusqlite::Connection,
    client_id: &str,
    redirect_uri: &str,
) -> rusqlite::Result<Option<String>> {
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT name, redirect_uris FROM oauth_clients WHERE id = ?1",
            [client_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(row.and_then(|(name, uris)| {
        let uris: Vec<String> = serde_json::from_str(&uris).unwrap_or_default();
        uris.iter().any(|u| u == redirect_uri).then_some(name)
    }))
}

fn unknown_client() -> Rejection {
    (
        StatusCode::BAD_REQUEST,
        "This sign-in link is not from a registered app.".into(),
    )
}

#[derive(Deserialize)]
pub(crate) struct ClientQuery {
    client_id: String,
    redirect_uri: String,
}

/// What the consent page shows, and its check before redirecting anywhere.
pub(crate) async fn client(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ClientQuery>,
) -> Result<Json<Value>, Rejection> {
    state
        .db(move |conn| {
            let name = client_name(conn, &q.client_id, &q.redirect_uri).map_err(internal)?;
            let name = name.ok_or_else(unknown_client)?;
            Ok(Json(json!({ "name": name })))
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Approval {
    client_id: String,
    redirect_uri: String,
    code_challenge: String,
    code_challenge_method: String,
}

/// The user pressed Allow: issue a code for the signed-in account.
pub(crate) async fn authorize(
    State(state): State<Arc<AppState>>,
    auth: Authed,
    Json(a): Json<Approval>,
) -> Result<Json<Value>, Rejection> {
    let challenge_ok = a.code_challenge_method == "S256"
        && (43..=128).contains(&a.code_challenge.len())
        && a.code_challenge
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !challenge_ok {
        return Err((
            StatusCode::BAD_REQUEST,
            "The app must use PKCE (S256).".into(),
        ));
    }
    let st = Arc::clone(&state);
    state
        .db(move |conn| {
            client_name(conn, &a.client_id, &a.redirect_uri)
                .map_err(internal)?
                .ok_or_else(unknown_client)?;
            let code = random_token();
            let entry = Code {
                client_id: a.client_id,
                redirect_uri: a.redirect_uri,
                challenge: a.code_challenge,
                account_id: auth.account_id,
            };
            st.oauth_codes.put(code.clone(), entry, CODE_TTL_MS);
            Ok(Json(json!({ "code": code })))
        })
        .await
}

#[derive(Deserialize)]
pub(crate) struct TokenReq {
    grant_type: String,
    code: String,
    redirect_uri: String,
    client_id: String,
    code_verifier: String,
}

/// Code + PKCE verifier → an `mcp`-scoped bearer token.
pub(crate) async fn token(State(state): State<Arc<AppState>>, Form(t): Form<TokenReq>) -> Response {
    if t.grant_type != "authorization_code" {
        return oauth_error(
            StatusCode::BAD_REQUEST,
            "unsupported_grant_type",
            "Only authorization_code.",
        );
    }
    // Taken before it is checked, so a wrong guess burns the code too.
    let valid = state.oauth_codes.take(&t.code).filter(|c| {
        c.client_id == t.client_id
            && c.redirect_uri == t.redirect_uri
            && crate::google::code_challenge(&t.code_verifier) == c.challenge
    });
    let Some(code) = valid else {
        return oauth_error(
            StatusCode::BAD_REQUEST,
            "invalid_grant",
            "The code is invalid, expired or already used.",
        );
    };
    let minted = state
        .db(move |conn| {
            let tx = conn.transaction().map_err(internal)?;
            let name: String = tx
                .query_row(
                    "SELECT name FROM oauth_clients WHERE id = ?1",
                    [&code.client_id],
                    |r| r.get(0),
                )
                .map_err(internal)?;
            let token =
                mint_token(&tx, code.account_id, &format!("MCP: {name}")).map_err(internal)?;
            tx.execute(
                "UPDATE tokens SET scope = 'mcp' WHERE token_hash = ?1",
                [token_hash(&token)],
            )
            .map_err(internal)?;
            tx.commit().map_err(internal)?;
            Ok(token)
        })
        .await;
    match minted {
        Ok(token) => (
            [(header::CACHE_CONTROL, "no-store")],
            Json(json!({ "access_token": token, "token_type": "Bearer", "scope": "mcp" })),
        )
            .into_response(),
        Err(r) => r.into_response(),
    }
}
