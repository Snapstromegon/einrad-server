//! A fixed setup token from `SETUP_TOKEN` (ADR 0011): it replaces the
//! generated one, and it never reaches the log, the token file or `Debug`.

mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use common::TempDir;
use einrad_server::{
    config::{Bootstrap, CliArgs, ConfigFile},
    setup::{
        Access, TOKEN_FILE_NAME,
        database::{DatabaseState, router},
    },
};
use tower::ServiceExt;
use url::Url;

const FIXED: &str = "dummy-fixed-token-for-tests";

fn access(dir: &TempDir, fixed: Option<&str>) -> std::sync::Arc<Access> {
    Access::with_fixed_token(
        Some(Url::parse("https://cup.example.org").unwrap()),
        &dir.0.join("config.toml"),
        fixed.map(str::to_string),
    )
}

#[test]
fn a_fixed_token_is_the_token_instead_of_a_generated_one() {
    let dir = TempDir::new();
    let access = access(&dir, Some(FIXED));
    assert!(access.token_matches(FIXED));
    assert!(access.token_matches(&format!("https://cup.example.org/setup?token={FIXED}")));
    assert!(!access.token_matches("something-else"));
    assert!(!access.token_matches(""));
}

#[test]
fn a_fixed_token_is_neither_logged_nor_written_to_the_token_file() {
    let dir = TempDir::new();
    let access = access(&dir, Some(FIXED));
    assert!(!access.token_line().contains(FIXED));
    assert!(access.token_line().contains("SETUP_TOKEN"));
    access.write_token_file().unwrap();
    let content = std::fs::read_to_string(dir.0.join(TOKEN_FILE_NAME)).unwrap();
    assert!(!content.contains(FIXED), "{content}");
    assert!(content.contains("SETUP_TOKEN"), "{content}");
    assert!(!format!("{access:?}").contains(FIXED));
}

#[test]
fn a_blank_fixed_token_counts_as_unset() {
    let dir = TempDir::new();
    for blank in [None, Some(""), Some("   ")] {
        let access = access(&dir, blank);
        assert_eq!(access.token().len(), 64, "a generated token");
        assert!(!access.token_matches(blank.unwrap_or("x")));
        assert!(access.token_line().contains(access.token()));
    }
}

#[tokio::test]
async fn the_database_step_accepts_exactly_the_fixed_token() {
    let dir = TempDir::new();
    let access = access(&dir, Some(FIXED));
    let app = router(DatabaseState::new(access, dir.0.join(".env")));
    let call = |token: &'static str| {
        let app = app.clone();
        async move {
            app.oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri("/api/setup/database")
                    .header("x-setup-token", token)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
            .status()
        }
    };
    assert_eq!(call(FIXED).await, StatusCode::OK);
    assert_eq!(call("wrong").await, StatusCode::UNAUTHORIZED);
}

#[test]
fn the_setup_token_comes_from_the_cli_or_environment_and_is_redacted() {
    let cli = CliArgs {
        setup_token: Some(FIXED.into()),
        ..Default::default()
    };
    let bootstrap = Bootstrap::resolve(&cli, &ConfigFile::default());
    assert_eq!(bootstrap.setup_token.as_deref(), Some(FIXED));
    assert!(!format!("{cli:?}").contains(FIXED));
    assert!(!format!("{bootstrap:?}").contains(FIXED));

    for blank in ["", "  "] {
        let cli = CliArgs {
            setup_token: Some(blank.into()),
            ..Default::default()
        };
        assert_eq!(
            Bootstrap::resolve(&cli, &ConfigFile::default()).setup_token,
            None
        );
    }
}

#[test]
fn the_config_file_has_no_setup_token() {
    assert!(ConfigFile::parse("[server]\nsetup_token = \"x\"").is_err());
}
