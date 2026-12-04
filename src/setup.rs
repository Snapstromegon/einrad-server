//! First-run setup (ADR 0011): the server starts in setup instead of
//! refusing to start when its system config is incomplete or there is no
//! admin. This module decides that, makes the **setup token** and serves the
//! gate: the setup shell for every page, 503 for every other API.
//!
//! The gate is a router of its own with no database, mailer or JWT keys, so
//! nothing of the incomplete config is reachable by construction. The
//! completion and the handover to the normal server build on [`SetupState`].

use std::{
    fmt,
    future::Future,
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
};

use axum::{
    Json, Router,
    body::Body,
    extract::{Request, State},
    http::{HeaderValue, Method, StatusCode, Uri, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use axum_extra::extract::cookie::Cookie;
use sqlx::SqlitePool;
use tower::ServiceExt;
use tracing::{info, warn};
use url::Url;

use crate::{config::Settings, http_server::routes::StaticAssets, roles::Role};

mod access;
mod complete;
pub mod database;
pub use access::{Access, HasAccess, SetupAuth};
use access::{SESSION_COOKIE, exchange_token, session};
pub use complete::{
    AdminInput, CompleteError, CompleteInput, Completed, SetupEnv, Source, Status, TestMailInput,
};

/// The file the setup token is written to, next to the config path.
pub const TOKEN_FILE_NAME: &str = "einrad-server-setup-token.txt";
/// The setup page, which every page path serves while the setup is pending.
const SHELL: &str = "setup.html";
const PENDING_MESSAGE: &str = "first-run setup pending";

/// Why the server is in first-run setup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingReason {
    /// Required system settings are missing; the text lists them.
    IncompleteConfig(String),
    /// The database has no system admin.
    NoSystemAdmin,
}

impl fmt::Display for PendingReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IncompleteConfig(missing) => {
                write!(f, "the system config is incomplete. {missing}")
            }
            Self::NoSystemAdmin => write!(f, "the database has no system admin"),
        }
    }
}

/// Whether the server has to start in first-run setup: exactly when it
/// would otherwise refuse to start. `settings` is the result of
/// [`Settings::resolve`].
///
/// # Errors
/// If the database can't be read.
pub async fn pending_reason(
    settings: &Result<Settings, String>,
    db: &SqlitePool,
) -> sqlx::Result<Option<PendingReason>> {
    if let Err(missing) = settings {
        return Ok(Some(PendingReason::IncompleteConfig(missing.clone())));
    }
    let admins = sqlx::query_scalar!(
        r#"SELECT COUNT(*) as "count!: i64" FROM user_roles WHERE role = ?"#,
        Role::SystemAdmin
    )
    .fetch_one(db)
    .await?;
    Ok((admins == 0).then_some(PendingReason::NoSystemAdmin))
}

/// The directory of the config path (`--config`/`CONFIG`, default `./`),
/// where the token file goes.
#[must_use]
pub fn config_dir(config: Option<&Path>) -> PathBuf {
    match config.and_then(Path::parent) {
        Some(dir) if !dir.as_os_str().is_empty() => dir.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

/// Deletes the token file. Returns whether there was one.
fn remove_token_file(path: &Path) -> io::Result<bool> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// A normal start deletes a token file left behind (e.g. by a hand-made or
/// uploaded config that made the setup unnecessary). A failing delete only
/// warns; the file's content is never logged.
pub fn remove_stale_token_file(config_dir: &Path) {
    let path = config_dir.join(TOKEN_FILE_NAME);
    match remove_token_file(&path) {
        Ok(true) => info!("Removed the stale setup token file {}", path.display()),
        Ok(false) => {}
        Err(e) => warn!(
            "Couldn't delete the stale setup token file {}: {e}",
            path.display()
        ),
    }
}

/// 32 random bytes as hex.
fn random_secret() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("the system has no source of randomness");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The token in `input`: the bare token, or the value of `token=` in a pasted
/// URL (or its query).
fn extract_token(input: &str) -> &str {
    let input = input.trim();
    match input.split_once("token=") {
        Some((_, rest)) => rest
            .split(|c: char| c == '&' || c == '#' || c.is_whitespace())
            .next()
            .unwrap_or(""),
        None => input,
    }
}

/// The state of a pending first-run setup, shared by the setup API.
pub struct SetupState {
    access: Arc<Access>,
    env: SetupEnv,
    /// The completion's lock; `true` once the setup is done.
    completion: tokio::sync::Mutex<bool>,
    /// Mirrors the lock's flag for the cheap check in front of every endpoint.
    done: AtomicBool,
    /// At most one test mail at a time: it connects to a server of the
    /// caller's choice.
    test_mail: tokio::sync::Semaphore,
    /// What serves everything outside the setup API: the gate, until the
    /// handover swaps in the normal server's router.
    switch: RwLock<Router>,
    /// How far the handover is; see [`Handover`].
    handover: AtomicU8,
}

/// How far the handover into normal mode is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Handover {
    /// The setup is pending or being completed.
    Pending = 0,
    /// The normal server is being built; the gate still answers.
    Switching = 1,
    /// The normal server is serving.
    Done = 2,
    /// The setup is saved but the switch failed: only a restart helps.
    Failed = 3,
}

// No derive: the token and the environment's secrets must never be printed.
impl fmt::Debug for SetupState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SetupState").finish_non_exhaustive()
    }
}

impl SetupState {
    /// A new setup with a new token. `base_url` is the configured one, if
    /// any; the token file goes next to the config path of `env`.
    #[must_use]
    pub fn new(base_url: Option<Url>, env: SetupEnv) -> Arc<Self> {
        let access = Access::new(base_url, &env.config_path);
        Self::with_access(access, env)
    }

    /// A new setup that continues with the token of an earlier step, e.g. the
    /// database step, so the browser stays unlocked.
    #[must_use]
    pub fn with_access(access: Arc<Access>, env: SetupEnv) -> Arc<Self> {
        Arc::new(Self {
            access,
            env,
            completion: tokio::sync::Mutex::new(false),
            done: AtomicBool::new(false),
            test_mail: tokio::sync::Semaphore::new(1),
            switch: RwLock::new(Router::new().fallback(gate)),
            handover: AtomicU8::new(Handover::Pending as u8),
        })
    }

    fn set_handover(&self, phase: Handover) {
        self.handover.store(phase as u8, Ordering::SeqCst);
    }

    /// Whether the setup is saved but only a restart can switch to normal mode.
    fn restart_required(&self) -> bool {
        self.handover.load(Ordering::SeqCst) == Handover::Failed as u8
    }

    /// Replaces what serves everything outside the setup API. Requests
    /// already running finish on the router they started with.
    fn switch_to(&self, router: Router) {
        *self.switch.write().unwrap() = router;
    }

    fn current(&self) -> Router {
        self.switch.read().unwrap().clone()
    }

    fn is_done(&self) -> bool {
        self.done.load(Ordering::SeqCst)
    }

    /// Ends the setup: the token file is deleted and every session ends.
    fn finish(&self) {
        self.access.finish();
        self.done.store(true, Ordering::SeqCst);
    }

    #[must_use]
    pub fn token(&self) -> &str {
        self.access.token()
    }

    #[must_use]
    pub fn token_file(&self) -> &Path {
        self.access.token_file()
    }

    /// What the file and the log show: the clickable setup URL if a base_url
    /// is configured, otherwise only the bare token.
    #[must_use]
    pub fn token_line(&self) -> String {
        self.access.token_line()
    }

    /// Writes the token file (mode 0600), replacing an older one.
    ///
    /// # Errors
    /// If the file can't be written, e.g. the directory doesn't exist or isn't writable.
    pub fn write_token_file(&self) -> io::Result<()> {
        self.access.write_token_file()
    }

    /// Logs the token and writes the token file; if that fails, the token is
    /// only in the log.
    pub fn announce(&self, reason: &PendingReason) {
        warn!("Starting in first-run setup: {reason}.");
        self.access.announce();
    }

    /// Whether `input` (the bare token or a URL with `token=`) is the token.
    #[must_use]
    pub fn token_matches(&self, input: &str) -> bool {
        self.access.token_matches(input)
    }

    fn secure_cookie(&self) -> bool {
        self.access.secure_cookie()
    }
}

impl HasAccess for SetupState {
    fn access(&self) -> &Access {
        &self.access
    }
}

fn pending() -> Response {
    (StatusCode::SERVICE_UNAVAILABLE, PENDING_MESSAGE).into_response()
}

/// Everything outside the setup API: the setup shell for pages, its assets,
/// 503 for every other API route.
async fn gate(method: Method, uri: Uri) -> Response {
    let path = uri.path();
    let is_api = ["/api", "/metrics", "/swagger", "/openapi.json"]
        .iter()
        .any(|prefix| {
            path.strip_prefix(prefix)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        });
    if is_api || !matches!(method, Method::GET | Method::HEAD) {
        return pending();
    }
    let name = path.trim_start_matches('/');
    let asset = (name != "index.html" && name != SHELL)
        .then(|| StaticAssets::get(name))
        .flatten();
    let (file, mime) = match asset {
        Some(file) => {
            let mime = mime_guess::from_path(name)
                .first_or_octet_stream()
                .to_string();
            (file, mime)
        }
        None => match StaticAssets::get(SHELL) {
            Some(file) => (file, "text/html; charset=utf-8".to_string()),
            None => {
                warn!("static/{SHELL} is missing; build the frontend");
                return (StatusCode::INTERNAL_SERVER_ERROR, "setup page missing").into_response();
            }
        },
    };
    let mut response = (StatusCode::OK, file.data.into_owned()).into_response();
    let headers = response.headers_mut();
    if let Ok(mime) = HeaderValue::from_str(&mime) {
        headers.insert(header::CONTENT_TYPE, mime);
    }
    // The page's address may carry the token.
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

/// In front of every setup endpoint: once the setup is done they all answer
/// "already done", and no response is cached (some carry secrets).
async fn setup_api_guard(
    State(state): State<Arc<SetupState>>,
    request: Request,
    next: Next,
) -> Response {
    let mut response = if state.is_done() {
        already_done(&state)
    } else {
        next.run(request).await
    };
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn already_done(state: &SetupState) -> Response {
    (
        StatusCode::GONE,
        Json(serde_json::json!({
            "error": "first-run setup already done",
            "complete": true,
            "restart_required": state.restart_required(),
        })),
    )
        .into_response()
}

/// Everything outside the setup API goes to whatever the switch holds now.
async fn switched(State(state): State<Arc<SetupState>>, request: Request<Body>) -> Response {
    let router = state.current();
    match router.oneshot(request).await {
        Ok(response) => response,
        Err(never) => match never {},
    }
}

fn failure(status: StatusCode, message: &str) -> Response {
    (status, Json(serde_json::json!({ "error": message }))).into_response()
}

/// The database step is over once the setup proper runs.
async fn database_step(_auth: SetupAuth) -> Response {
    Json(serde_json::json!({ "needed": false })).into_response()
}

async fn status(_auth: SetupAuth, State(state): State<Arc<SetupState>>) -> Response {
    match complete::status(&state.env).await {
        Ok(status) => Json(status).into_response(),
        Err(e) => failure(StatusCode::INTERNAL_SERVER_ERROR, &e),
    }
}

async fn test_mail(
    _auth: SetupAuth,
    State(state): State<Arc<SetupState>>,
    Json(input): Json<TestMailInput>,
) -> Response {
    let Ok(_permit) = state.test_mail.try_acquire() else {
        return failure(StatusCode::TOO_MANY_REQUESTS, "a test mail is being sent");
    };
    match complete::test_mail(&state.env, input).await {
        Ok(()) => Json(serde_json::json!({ "ok": true })).into_response(),
        Err(error) => Json(serde_json::json!({ "ok": false, "error": error })).into_response(),
    }
}

async fn complete_setup(
    _auth: SetupAuth,
    State(state): State<Arc<SetupState>>,
    Json(input): Json<CompleteInput>,
) -> Response {
    // Its own task: a client that disconnects must not cancel the completion
    // between writing the file and creating the admin.
    let task_state = state.clone();
    let task_secure = state.secure_cookie();
    let result = tokio::spawn(async move { complete::complete(&task_state, input).await }).await;
    match result {
        Ok(Ok(mut done)) => {
            // The admin's session cookie, and the end of the setup cookie.
            let jar = done.session.take().unwrap_or_default().add(
                Cookie::build((SESSION_COOKIE, ""))
                    .path("/api/setup")
                    .secure(task_secure)
                    .max_age(time::Duration::ZERO)
                    .build(),
            );
            (jar, Json(done)).into_response()
        }
        Ok(Err(CompleteError::AlreadyDone)) => already_done(&state),
        Ok(Err(CompleteError::Invalid(errors))) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({ "errors": errors })),
        )
            .into_response(),
        Ok(Err(CompleteError::Conflict {
            reason,
            path,
            content,
            partial,
        })) => (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "reason": reason,
                "config_path": path,
                "config_content": content,
                // If true, add these lines to the existing file instead.
                "partial": partial,
            })),
        )
            .into_response(),
        Ok(Err(CompleteError::Failed(e))) => {
            warn!("First-run setup failed: {e}");
            failure(StatusCode::INTERNAL_SERVER_ERROR, &e)
        }
        Err(e) => {
            // A panic after the setup was saved: only a restart helps.
            if state.is_done() {
                state.set_handover(Handover::Failed);
            }
            warn!("First-run setup task failed: {e}");
            failure(StatusCode::INTERNAL_SERVER_ERROR, "setup failed")
        }
    }
}

/// The router the process serves from the first request on: the setup API,
/// and behind it the gate, which the handover replaces by the normal server.
pub fn router(state: Arc<SetupState>) -> Router {
    Router::new()
        .route(
            "/api/setup/session",
            get(session).post(exchange_token::<Arc<SetupState>>),
        )
        .route("/api/setup/database", get(database_step))
        .route("/api/setup/status", get(status))
        .route("/api/setup/test-mail", post(test_mail))
        .route("/api/setup/complete", post(complete_setup))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            setup_api_guard,
        ))
        .fallback(switched)
        .with_state(state)
}

/// Serves `router` on `listener` until `shutdown` completes.
///
/// # Errors
/// If serving fails.
pub async fn serve(
    listener: tokio::net::TcpListener,
    router: Router,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> io::Result<()> {
    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown)
        .await
}
