//! The first step of the first-run setup (ADR 0028): a server with no
//! database configured asks for the database path before anything else and
//! writes `DATABASE_URL` to the local `.env` file.
//!
//! This step runs before any database exists, so it has a gate of its own:
//! the token exchange of the setup (the same token and sessions, see
//! [`Access`]), the database step's two endpoints and the setup shell for
//! every page. The server then continues in the same process with the chosen
//! database; the setup proper takes over the token.

use std::{
    future::Future,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use sqlx::sqlite::SqliteConnectOptions;
use tracing::{info, warn};

use super::{Access, HasAccess, SetupAuth, exchange_token, gate, session};

/// What the path field of the wizard suggests. It is only a suggestion: the
/// server has no built-in database, the path has to be submitted.
pub const SUGGESTED_PATH: &str = "./db.sqlite";

/// What stays unescaped in the path part of the URL.
const URL_PATH: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'/')
    .remove(b'.')
    .remove(b'-')
    .remove(b'_')
    .remove(b'~');

/// The `DATABASE_URL` for a path typed into the wizard: a relative path stays
/// relative (to the working directory, like the `.env` it is written to).
///
/// # Errors
/// If the path is empty, or is a URL or a SQLite special name.
pub fn database_url_for_path(path: &str) -> Result<String, String> {
    let path = path.trim();
    if path.is_empty() {
        return Err("Gib den Pfad der Datenbank an.".to_string());
    }
    if path.contains(['\n', '\r', '\0']) {
        return Err("Der Pfad darf keine Zeilenumbrüche enthalten.".to_string());
    }
    if path.starts_with(':') || path.contains("://") || path.starts_with("sqlite:") {
        return Err("Gib einen Dateipfad an, keine URL.".to_string());
    }
    if path.ends_with('/') {
        return Err("Der Pfad muss eine Datei sein, kein Ordner.".to_string());
    }
    Ok(format!(
        "sqlite://{}?mode=rwc",
        utf8_percent_encode(path, URL_PATH)
    ))
}

/// Opens (and creates if it is missing) the SQLite file of `url`, to find out
/// before anything is written whether the server can use it.
///
/// # Errors
/// A message for the wizard if the file can't be opened or isn't a database.
pub async fn check_database(url: &str) -> Result<(), String> {
    use std::str::FromStr;
    let options = SqliteConnectOptions::from_str(url)
        .map_err(|e| format!("Der Pfad ist ungültig: {e}"))?
        .create_if_missing(true);
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .map_err(|e| format!("Die Datenbank kann nicht geöffnet werden: {e}"))?;
    let result = sqlx::query("SELECT COUNT(*) FROM sqlite_master")
        .execute(&pool)
        .await
        .map(|_| ())
        .map_err(|e| format!("Die Datei ist keine SQLite-Datenbank: {e}"));
    pool.close().await;
    result
}

/// `content` with `key=value` set: the first line that sets `key` is
/// replaced, otherwise the line is appended. Other lines stay as they are.
#[must_use]
pub fn upsert_env_line(content: &str, key: &str, value: &str) -> String {
    let new_line = format!("{key}={value}");
    let sets_key = |line: &str| {
        let line = line.trim_start();
        let line = line.strip_prefix("export ").unwrap_or(line).trim_start();
        line.strip_prefix(key)
            .is_some_and(|rest| rest.trim_start().starts_with('='))
    };
    let mut out = String::new();
    let mut replaced = false;
    for line in content.lines() {
        if !replaced && sets_key(line) {
            out.push_str(&new_line);
            replaced = true;
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    if !replaced {
        out.push_str(&new_line);
        out.push('\n');
    }
    out
}

/// Writes `key=value` into the env file, creating it if it is missing.
///
/// # Errors
/// If the file can't be read or written.
pub fn write_env_var(path: &Path, key: &str, value: &str) -> io::Result<()> {
    let content = match std::fs::read_to_string(path) {
        Ok(content) => content,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    std::fs::write(path, upsert_env_line(&content, key, value))
}

/// The database step of a pending setup.
pub struct DatabaseState {
    access: Arc<Access>,
    env_file: PathBuf,
    /// The URL once it is chosen and written; ends the step.
    chosen: Mutex<Option<String>>,
    finished: tokio::sync::Notify,
    /// Serializes submissions: the check and the write run one at a time.
    submit: tokio::sync::Mutex<()>,
}

impl HasAccess for DatabaseState {
    fn access(&self) -> &Access {
        &self.access
    }
}

impl DatabaseState {
    /// `env_file` is the `.env` file that gets `DATABASE_URL`.
    #[must_use]
    pub fn new(access: Arc<Access>, env_file: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            access,
            env_file,
            chosen: Mutex::new(None),
            finished: tokio::sync::Notify::new(),
            submit: tokio::sync::Mutex::new(()),
        })
    }

    fn is_chosen(&self) -> bool {
        self.chosen.lock().unwrap().is_some()
    }

    /// The chosen `DATABASE_URL`, once there is one.
    #[must_use]
    pub fn chosen(&self) -> Option<String> {
        self.chosen.lock().unwrap().clone()
    }
}

#[derive(Deserialize)]
struct PathBody {
    path: String,
}

fn failure(status: StatusCode, message: &str) -> Response {
    (status, Json(serde_json::json!({ "error": message }))).into_response()
}

async fn show(_auth: SetupAuth, State(state): State<Arc<DatabaseState>>) -> Response {
    Json(serde_json::json!({
        "needed": !state.is_chosen(),
        "suggested_path": SUGGESTED_PATH,
        "env_file": state.env_file.display().to_string(),
    }))
    .into_response()
}

async fn choose(
    _auth: SetupAuth,
    State(state): State<Arc<DatabaseState>>,
    Json(body): Json<PathBody>,
) -> Response {
    let _one_at_a_time = state.submit.lock().await;
    if state.is_chosen() {
        return failure(StatusCode::CONFLICT, "Die Datenbank ist schon gewählt.");
    }
    let url = match database_url_for_path(&body.path) {
        Ok(url) => url,
        Err(message) => return invalid(&message),
    };
    if let Err(message) = check_database(&url).await {
        return invalid(&message);
    }
    if let Err(e) = write_env_var(&state.env_file, "DATABASE_URL", &url) {
        warn!(
            "Couldn't write DATABASE_URL to {}: {e}",
            state.env_file.display()
        );
        // Nothing is chosen: the server doesn't continue with a database it
        // couldn't remember. The line is shown so it can be added by hand.
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({
                "error": format!(
                    "Die Datei {} kann nicht geschrieben werden: {e}",
                    state.env_file.display()
                ),
                "env_file": state.env_file.display().to_string(),
                "line": format!("DATABASE_URL={url}"),
            })),
        )
            .into_response();
    }
    info!("Wrote DATABASE_URL to {}", state.env_file.display());
    *state.chosen.lock().unwrap() = Some(url);
    state.finished.notify_one();
    Json(serde_json::json!({ "ok": true })).into_response()
}

fn invalid(message: &str) -> Response {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(serde_json::json!({ "errors": { "path": message } })),
    )
        .into_response()
}

async fn no_store(request: axum::extract::Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// What the process serves while it has no database: the token exchange, the
/// database step, and the gate (setup shell for pages, 503 for other APIs).
pub fn router(state: Arc<DatabaseState>) -> Router {
    Router::new()
        .route(
            "/api/setup/session",
            get(session).post(exchange_token::<Arc<DatabaseState>>),
        )
        .route("/api/setup/database", get(show).post(choose))
        .fallback(gate)
        .layer(middleware::from_fn(no_store))
        .with_state(state)
}

/// Serves the database step on `listener` until a database is chosen or
/// `shutdown` completes. Returns the chosen `DATABASE_URL`, or `None` if the
/// server was shut down first.
///
/// # Errors
/// If serving fails.
pub async fn serve(
    listener: tokio::net::TcpListener,
    state: Arc<DatabaseState>,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> io::Result<Option<String>> {
    let finished = state.clone();
    super::serve(listener, router(state.clone()), async move {
        tokio::select! {
            () = finished.finished.notified() => {},
            () = shutdown => {},
        }
    })
    .await?;
    Ok(state.chosen())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    #[test]
    fn a_path_becomes_a_creating_sqlite_url() {
        assert_eq!(
            database_url_for_path("./db.sqlite").unwrap(),
            "sqlite://./db.sqlite?mode=rwc"
        );
        assert_eq!(
            database_url_for_path(" /var/lib/cup/db.sqlite ").unwrap(),
            "sqlite:///var/lib/cup/db.sqlite?mode=rwc"
        );
    }

    #[test]
    fn special_characters_survive_the_round_trip() {
        let url = database_url_for_path("./my cup/100%?#db.sqlite").unwrap();
        assert!(!url.contains(' ') && !url.contains('#'), "{url}");
        let options = SqliteConnectOptions::from_str(&url).unwrap();
        assert_eq!(
            options.get_filename(),
            Path::new("./my cup/100%?#db.sqlite")
        );
    }

    #[test]
    fn nothing_but_a_file_path_is_accepted() {
        for bad in [
            "",
            "  ",
            "sqlite://x",
            ":memory:",
            "a\nb",
            "dir/",
            "file:x.db?x=y://z",
        ] {
            assert!(database_url_for_path(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn an_env_line_is_appended_or_replaced() {
        assert_eq!(upsert_env_line("", "K", "v"), "K=v\n");
        assert_eq!(upsert_env_line("A=1", "K", "v"), "A=1\nK=v\n");
        assert_eq!(
            upsert_env_line("A=1\n# note\nK=old\nB=2\nK=again\n", "K", "v"),
            "A=1\n# note\nK=v\nB=2\nK=again\n"
        );
        assert_eq!(upsert_env_line("export K = old\n", "K", "v"), "K=v\n");
        // A longer key with the same start and a comment are not the key.
        assert_eq!(
            upsert_env_line("KEY=1\n# K=2\n", "K", "v"),
            "KEY=1\n# K=2\nK=v\n"
        );
    }
}
