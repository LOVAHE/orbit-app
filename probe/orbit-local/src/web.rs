use crate::blob::{self, Blobs, Refused};
use crate::vault::{Store, Vault};
use axum::{
    body::Bytes,
    extract::{Path as AxPath, Request, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode, Uri},
    middleware::Next,
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
    Json, Router,
};
use orbit_serve::{bad, codec, cookie, token, versions, Api, ApiErr, Host};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub const USER: &str = "local";
const SESSION: &str = "local";
const MAX_VAULT_BYTES: usize = 2 * 1024 * 1024;
const MIB: u64 = 1024 * 1024;
const SNAPSHOTS: versions::Limits = versions::Limits { files: 1000, keep: 25, bytes: 500 * MIB, per_server: false };

pub struct Local {
    token: String,
    host: String,
    origin: String,
    gen: AtomicU64,
}

impl Local {
    pub fn new(token: String, port: u16, gen: u64) -> Local {
        Local { token, host: format!("127.0.0.1:{port}"), origin: format!("http://127.0.0.1:{port}"), gen: AtomicU64::new(gen) }
    }

    fn holds_cookie(&self, headers: &HeaderMap) -> bool {
        cookie(headers, "orbit_sid").is_some_and(|c| codec::ct_eq(c.as_bytes(), self.token.as_bytes()))
    }

    fn right_host(&self, headers: &HeaderMap) -> bool {
        headers.get(header::HOST).and_then(|v| v.to_str().ok()) == Some(self.host.as_str())
    }

    fn right_origin(&self, headers: &HeaderMap) -> bool {
        headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) == Some(self.origin.as_str())
    }
}

impl Host for Local {
    fn caller(&self, headers: &HeaderMap) -> Api<(String, String)> {
        if self.holds_cookie(headers) {
            Ok((SESSION.to_string(), USER.to_string()))
        } else {
            Err(ApiErr(StatusCode::UNAUTHORIZED, "signed_out"))
        }
    }

    fn check_origin(&self, headers: &HeaderMap) -> Api<()> {
        if self.right_origin(headers) {
            Ok(())
        } else {
            Err(ApiErr(StatusCode::FORBIDDEN, "bad_origin"))
        }
    }

    fn alive(&self, _sid: &str) -> bool {
        true
    }

    fn sessions_of(&self, _user: &str) -> HashSet<String> {
        HashSet::from([SESSION.to_string()])
    }

    fn open_post(&self, _path: &str) -> bool {
        false
    }

    fn live_caps(&self, _user: &str) -> (usize, usize) {
        (32, 64)
    }

    fn snapshots(&self, _user: &str) -> (&'static str, versions::Limits) {
        ("local", SNAPSHOTS)
    }

    fn ssh_try(&self, _user: &str, _target: &str) -> Api<()> {
        Ok(())
    }

    fn ssh_failed(&self, _user: &str, _target: &str) {}

    fn ssh_signed_in(&self, _user: &str, _target: &str) {}

    fn note(&self, _user: &str, _what: &str) {}

    fn vault_gen(&self, _user: &str) -> u64 {
        self.gen.load(Ordering::Relaxed)
    }
}

pub struct Core {
    pub serve: orbit_serve::Shared,
    pub local: Arc<Local>,
    pub entered: AtomicBool,
    pub proof: String,
    pub seed: String,
    pub store: Store,
    pub vault: tokio::sync::Mutex<Vault>,
    pub blobs: Mutex<Blobs>,
    pub version: String,
    pub platform: String,
    pub ui: Option<PathBuf>,
}

pub type Shared = Arc<Core>;

fn refused() -> Response {
    (StatusCode::FORBIDDEN, Json(json!({ "error": "forbidden" }))).into_response()
}

async fn access(State(core): State<Shared>, req: Request, next: Next) -> Response {
    let local = &core.local;
    if !local.right_host(req.headers()) {
        return refused();
    }
    if req.uri().path() == "/enter" || req.uri().path().starts_with("/alive/") {
        return next.run(req).await;
    }
    if !local.holds_cookie(req.headers()) {
        return refused();
    }
    let foreign = req.headers().contains_key(header::ORIGIN) && !local.right_origin(req.headers());
    if foreign || (!matches!(*req.method(), Method::GET | Method::HEAD) && !local.right_origin(req.headers())) {
        return refused();
    }
    next.run(req).await
}

async fn enter(State(core): State<Shared>, uri: Uri) -> Response {
    let k = uri.query().and_then(|q| q.split('&').find_map(|p| p.strip_prefix("k=")));
    let right = k.is_some_and(|k| codec::ct_eq(k.as_bytes(), core.local.token.as_bytes()));
    if !right || core.entered.swap(true, Ordering::SeqCst) {
        return refused();
    }
    let set = format!("orbit_sid={}; HttpOnly; SameSite=Strict; Path=/", core.local.token);
    ([(header::SET_COOKIE, set)], Redirect::to("/app/")).into_response()
}

pub fn prove(proof: &str, challenge: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(proof.as_bytes());
    h.update(b"\n");
    h.update(challenge.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

async fn alive(State(core): State<Shared>, AxPath(challenge): AxPath<String>) -> Response {
    if challenge.is_empty() || challenge.len() > 64 {
        return refused();
    }
    prove(&core.proof, &challenge).into_response()
}

async fn me(State(core): State<Shared>) -> Json<Value> {
    let vault = core.vault.lock().await.clone();
    let (box_key, box_pq) = core.serve.box_key.published();
    Json(json!({
        "local": true,
        "signedIn": true,
        "registered": true,
        "userId": USER,
        "boxKey": codec::b64(&box_key),
        "boxPq": codec::b64(&box_pq),
        "seed": core.seed,
        "vault": { "blob": vault.blob, "gen": vault.gen },
        "version": core.version,
        "platform": core.platform,
    }))
}

async fn vault_get(State(core): State<Shared>) -> Json<Value> {
    let vault = core.vault.lock().await.clone();
    Json(json!({ "blob": vault.blob, "userId": USER, "gen": vault.gen }))
}

#[derive(Deserialize)]
struct VaultPut {
    blob: String,
    gen: Option<u64>,
}

async fn vault_put(State(core): State<Shared>, Json(req): Json<VaultPut>) -> Api<Json<Value>> {
    if req.blob.len() > MAX_VAULT_BYTES || codec::unb64(&req.blob).is_none() {
        return Err(bad("bad_vault"));
    }
    let save = async move {
        let mut held = core.vault.lock().await;
        if req.gen != Some(held.gen) {
            return Err(ApiErr(StatusCode::CONFLICT, "stale"));
        }
        let next = Vault { blob: Some(req.blob), gen: held.gen + 1 };
        let saving = next.clone();
        let core2 = core.clone();
        let saved = tokio::task::spawn_blocking(move || core2.store.save(&saving)).await;
        if !matches!(saved, Ok(Ok(()))) {
            return Err(ApiErr(StatusCode::INTERNAL_SERVER_ERROR, "not_saved"));
        }
        *held = next;
        core.local.gen.store(held.gen, Ordering::Relaxed);
        core.serve.vault_moved(USER, held.gen);
        Ok(Json(json!({ "ok": true, "gen": held.gen })))
    };
    tokio::spawn(save).await.unwrap_or(Err(ApiErr(StatusCode::INTERNAL_SERVER_ERROR, "not_saved")))
}

async fn blob_put(State(core): State<Shared>, headers: HeaderMap, body: Bytes) -> Api<Json<Value>> {
    let name = blob::file_name(headers.get("x-orbit-name").and_then(|v| v.to_str().ok()));
    let kind = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).filter(|v| HeaderValue::from_str(v).is_ok() && v.len() <= 200).unwrap_or("application/octet-stream").to_string();
    let id = token(18);
    match core.blobs.lock().unwrap_or_else(|e| e.into_inner()).put(id.clone(), name, kind, body) {
        Ok(()) => Ok(Json(json!({ "id": id }))),
        Err(Refused::TooBig) => Err(ApiErr(StatusCode::PAYLOAD_TOO_LARGE, "too_big")),
        Err(Refused::Full) => Err(ApiErr(StatusCode::TOO_MANY_REQUESTS, "busy")),
    }
}

async fn blob_get(State(core): State<Shared>, AxPath(id): AxPath<String>) -> Api<Response> {
    let b = core.blobs.lock().unwrap_or_else(|e| e.into_inner()).take(&id).ok_or(ApiErr(StatusCode::NOT_FOUND, "gone"))?;
    let kind = HeaderValue::from_str(&b.kind).unwrap_or(HeaderValue::from_static("application/octet-stream"));
    let disposition = HeaderValue::from_str(&blob::disposition(&b.name)).unwrap_or(HeaderValue::from_static("attachment"));
    let sandbox = (header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("sandbox"));
    let nosniff = (header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    Ok(([(header::CONTENT_TYPE, kind), (header::CONTENT_DISPOSITION, disposition), sandbox, nosniff], b.bytes).into_response())
}

fn page(core: &Shared) -> Router {
    match &core.ui {
        Some(dir) => Router::new().fallback_service(
            tower_http::services::ServeDir::new(dir).precompressed_br().precompressed_gzip().not_found_service(tower_http::services::ServeFile::new(dir.join("app/404.html"))),
        ),
        None => Router::new().fallback(crate::ui::serve),
    }
}

pub fn router(core: Shared) -> Router {
    let api = Router::new()
        .route("/me", get(me))
        .route("/vault", get(vault_get).put(vault_put))
        .route("/local/blob", post(blob_put).layer(axum::extract::DefaultBodyLimit::max(blob::MAX_HELD)))
        .route("/local/blob/:id", get(blob_get))
        .with_state(core.clone())
        .merge(orbit_serve::router(core.serve.clone()))
        .fallback(|| async { ApiErr(StatusCode::NOT_FOUND, "not_found") })
        .layer(axum::middleware::from_fn_with_state(core.serve.clone(), orbit_serve::gate));
    Router::new()
        .route("/", get(|| async { Redirect::temporary("/app/") }))
        .route("/enter", get(enter))
        .route("/alive/:challenge", get(alive))
        .with_state(core.clone())
        .nest("/api", api)
        .merge(page(&core))
        .layer(axum::middleware::from_fn_with_state(core, access))
        .layer(axum::middleware::from_fn(orbit_serve::response_headers))
}

pub fn seed_of(key: &[u8; 32]) -> String {
    use base64::Engine;
    let mut out = [0u8; 32];
    hkdf::Hkdf::<sha2::Sha256>::new(None, key).expand(b"orbit local page v1", &mut out).expect("hkdf");
    base64::engine::general_purpose::STANDARD.encode(out)
}

