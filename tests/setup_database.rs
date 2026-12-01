//! The database step of the first-run setup (ADR 0028): a server with no
//! database configured asks for the path and writes `DATABASE_URL` to `.env`.

mod common;

use std::{path::PathBuf, sync::Arc};

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use common::TempDir;
use einrad_server::config::CliArgs;
use einrad_server::setup::{
    Access, SetupEnv, SetupState,
    database::{DatabaseState, router, serve},
    router as setup_router,
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};
use tower::ServiceExt;

struct Harness {
    dir: TempDir,
    access: Arc<Access>,
    state: Arc<DatabaseState>,
    app: Router,
}

impl Harness {
    fn new() -> Self {
        let dir = TempDir::new();
        let access = Access::new(None, &dir.0.join("config.toml"));
        let state = DatabaseState::new(access.clone(), dir.0.join(".env"));
        Self {
            app: router(state.clone()),
            dir,
            access,
            state,
        }
    }

    fn env_file(&self) -> PathBuf {
        self.dir.0.join(".env")
    }

    async fn call(&self, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        self.call_with(method, uri, body, Some(self.access.token()))
            .await
    }

    async fn call_with(
        &self,
        method: Method,
        uri: &str,
        body: Option<Value>,
        token: Option<&str>,
    ) -> (StatusCode, Value) {
        let mut request = Request::builder().method(method).uri(uri);
        if let Some(token) = token {
            request = request.header("x-setup-token", token);
        }
        let body = match body {
            Some(body) => {
                request = request.header("content-type", "application/json");
                Body::from(body.to_string())
            }
            None => Body::empty(),
        };
        let response = self
            .app
            .clone()
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn choose(&self, path: &str) -> (StatusCode, Value) {
        self.call(
            Method::POST,
            "/api/setup/database",
            Some(json!({ "path": path })),
        )
        .await
    }

    fn db_path(&self, name: &str) -> String {
        self.dir.0.join(name).display().to_string()
    }
}

#[tokio::test]
async fn the_step_needs_the_setup_token() {
    let h = Harness::new();
    let (status, _) = h
        .call_with(Method::GET, "/api/setup/database", None, None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = h
        .call_with(
            Method::POST,
            "/api/setup/database",
            Some(json!({ "path": h.db_path("x.sqlite") })),
            Some("wrong"),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(!h.env_file().exists());
    assert_eq!(h.state.chosen(), None);
}

#[tokio::test]
async fn the_step_is_needed_until_a_database_is_chosen() {
    let h = Harness::new();
    let (status, body) = h.call(Method::GET, "/api/setup/database", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["needed"], true);
    assert_eq!(body["suggested_path"], "./db.sqlite");

    let (status, _) = h.choose(&h.db_path("cup.sqlite")).await;
    assert_eq!(status, StatusCode::OK);
    let (_, body) = h.call(Method::GET, "/api/setup/database", None).await;
    assert_eq!(body["needed"], false);
}

#[tokio::test]
async fn the_chosen_path_lands_in_the_env_file_next_to_other_lines() {
    let h = Harness::new();
    std::fs::write(h.env_file(), "HTTP_ADDRESS=0.0.0.0:8080\n").unwrap();
    let path = h.db_path("cup.sqlite");
    let (status, body) = h.choose(&path).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let url = format!("sqlite://{path}?mode=rwc");
    assert_eq!(
        std::fs::read_to_string(h.env_file()).unwrap(),
        format!("HTTP_ADDRESS=0.0.0.0:8080\nDATABASE_URL={url}\n")
    );
    assert_eq!(h.state.chosen(), Some(url));
    assert!(h.dir.0.join("cup.sqlite").exists());
}

#[tokio::test]
async fn an_unusable_path_is_refused_and_nothing_is_written() {
    let h = Harness::new();
    for path in [
        "".to_string(),
        "sqlite://x".to_string(),
        h.db_path("missing-folder/cup.sqlite"),
    ] {
        let (status, body) = h.choose(&path).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{path}: {body}");
        assert!(body["errors"]["path"].is_string(), "{body}");
    }
    assert!(!h.env_file().exists());
    assert_eq!(h.state.chosen(), None);
}

#[tokio::test]
async fn a_file_that_is_no_database_is_refused() {
    let h = Harness::new();
    std::fs::write(
        h.dir.0.join("notes.txt"),
        "this is not a database, but long enough to be read as one header",
    )
    .unwrap();
    let (status, body) = h.choose(&h.db_path("notes.txt")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert!(!h.env_file().exists());
}

#[tokio::test]
async fn an_unwritable_env_file_is_reported_with_the_line_to_add() {
    let dir = TempDir::new();
    let access = Access::new(None, &dir.0.join("config.toml"));
    // The directory of the env file doesn't exist.
    let state = DatabaseState::new(access.clone(), dir.0.join("no-such-dir/.env"));
    let h = Harness {
        app: router(state.clone()),
        dir,
        access,
        state,
    };
    let path = h.db_path("cup.sqlite");
    let (status, body) = h.choose(&path).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    assert_eq!(
        body["line"],
        format!("DATABASE_URL=sqlite://{path}?mode=rwc")
    );
    assert!(
        body["env_file"]
            .as_str()
            .unwrap()
            .ends_with("no-such-dir/.env")
    );
    assert_eq!(h.state.chosen(), None);
}

#[tokio::test]
async fn the_database_can_be_chosen_only_once() {
    let h = Harness::new();
    assert_eq!(h.choose(&h.db_path("a.sqlite")).await.0, StatusCode::OK);
    assert_eq!(
        h.choose(&h.db_path("b.sqlite")).await.0,
        StatusCode::CONFLICT
    );
    assert!(
        !std::fs::read_to_string(h.env_file())
            .unwrap()
            .contains("b.sqlite")
    );
}

#[tokio::test]
async fn everything_else_is_gated_until_there_is_a_database() {
    let h = Harness::new();
    for uri in ["/api/competitions", "/api/setup/status", "/metrics"] {
        let (status, _) = h.call_with(Method::GET, uri, None, None).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
    }
}

#[tokio::test]
async fn the_server_goes_on_in_the_same_process_with_the_same_token() {
    let h = Harness::new();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let serving = tokio::spawn(serve(
        listener,
        h.state.clone(),
        std::future::pending::<()>(),
    ));

    let path = h.db_path("cup.sqlite");
    let body = json!({ "path": path }).to_string();
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let request = format!(
        "POST /api/setup/database HTTP/1.1\r\nhost: x\r\nx-setup-token: {}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        h.access.token(),
        body.len()
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");

    let chosen = serving.await.unwrap().unwrap();
    assert_eq!(chosen, Some(format!("sqlite://{path}?mode=rwc")));

    // The setup proper continues with the token of the database step.
    let db = common::in_memory_migrated().await;
    let setup = SetupState::with_access(h.access.clone(), SetupEnv::new(db, CliArgs::default()));
    let app = setup_router(setup);
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/setup/database")
                .header("x-setup-token", h.access.token())
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["needed"], false);
}

#[tokio::test]
async fn a_shutdown_ends_the_step_without_a_database() {
    let h = Harness::new();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let chosen = serve(listener, h.state.clone(), async {}).await.unwrap();
    assert_eq!(chosen, None);
}
