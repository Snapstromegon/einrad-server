//! The JWT secret lives in the database's system settings (ADR 0028): a value
//! from the CLI, the environment or the config file updates it, otherwise the
//! stored value is used.

mod common;

use common::{TestApp, in_memory_migrated};
use einrad_server::{
    config::{CliArgs, ConfigFile},
    mailer::{MailHandle, MailUnavailable},
    reloadable_sqlite::ReloadableSqlite,
    system_settings::{self, SmtpSettings},
};

async fn stored(db: &sqlx::SqlitePool) -> Option<String> {
    system_settings::get(db).await.unwrap().jwt_secret
}

fn file_with_secret(secret: &str) -> ConfigFile {
    ConfigFile::parse(&format!("[auth]\njwt_secret = \"{secret}\"")).unwrap()
}

#[tokio::test]
async fn the_jwt_secret_can_be_stored_and_replaced() {
    let db = in_memory_migrated().await;
    assert_eq!(stored(&db).await, None);
    system_settings::set_jwt_secret(&db, "first").await.unwrap();
    system_settings::set_jwt_secret(&db, "second")
        .await
        .unwrap();
    assert_eq!(stored(&db).await.as_deref(), Some("second"));
}

#[tokio::test]
async fn the_environment_updates_the_stored_secret() {
    let db = in_memory_migrated().await;
    system_settings::set_jwt_secret(&db, "old").await.unwrap();
    let cli = CliArgs {
        jwt_secret: Some("from-env".into()),
        ..Default::default()
    };
    let effective = system_settings::resolve_jwt_secret(&db, cli, &ConfigFile::default())
        .await
        .unwrap();
    assert_eq!(effective.jwt_secret.as_deref(), Some("from-env"));
    assert_eq!(stored(&db).await.as_deref(), Some("from-env"));
}

#[tokio::test]
async fn the_config_file_updates_the_stored_secret() {
    let db = in_memory_migrated().await;
    let effective = system_settings::resolve_jwt_secret(
        &db,
        CliArgs::default(),
        &file_with_secret("from-file"),
    )
    .await
    .unwrap();
    assert_eq!(effective.jwt_secret.as_deref(), Some("from-file"));
    assert_eq!(stored(&db).await.as_deref(), Some("from-file"));
}

#[tokio::test]
async fn the_environment_beats_the_config_file() {
    let db = in_memory_migrated().await;
    let cli = CliArgs {
        jwt_secret: Some("from-env".into()),
        ..Default::default()
    };
    let effective = system_settings::resolve_jwt_secret(&db, cli, &file_with_secret("from-file"))
        .await
        .unwrap();
    assert_eq!(effective.jwt_secret.as_deref(), Some("from-env"));
}

#[tokio::test]
async fn without_a_configured_value_the_stored_secret_is_used() {
    let db = in_memory_migrated().await;
    system_settings::set_jwt_secret(&db, "stored")
        .await
        .unwrap();
    let effective =
        system_settings::resolve_jwt_secret(&db, CliArgs::default(), &ConfigFile::default())
            .await
            .unwrap();
    assert_eq!(effective.jwt_secret.as_deref(), Some("stored"));
}

#[tokio::test]
async fn a_blank_value_counts_as_unset() {
    let db = in_memory_migrated().await;
    system_settings::set_jwt_secret(&db, "stored")
        .await
        .unwrap();
    let cli = CliArgs {
        jwt_secret: Some("  ".into()),
        ..Default::default()
    };
    let effective = system_settings::resolve_jwt_secret(&db, cli, &ConfigFile::default())
        .await
        .unwrap();
    assert_eq!(effective.jwt_secret.as_deref(), Some("stored"));
}

#[tokio::test]
async fn nothing_anywhere_stays_unset() {
    let db = in_memory_migrated().await;
    let effective =
        system_settings::resolve_jwt_secret(&db, CliArgs::default(), &ConfigFile::default())
            .await
            .unwrap();
    assert_eq!(effective.jwt_secret, None);
    assert_eq!(stored(&db).await, None);
}

#[tokio::test]
async fn a_fresh_database_has_the_settings_row_with_nothing_set() {
    let db = in_memory_migrated().await;
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM system_settings")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(rows, 1);
    assert_eq!(system_settings::get(&db).await.unwrap().jwt_secret, None);
}

#[tokio::test]
async fn there_can_only_be_one_settings_row() {
    let db = in_memory_migrated().await;
    let second = sqlx::query("INSERT INTO system_settings (id) VALUES (2)")
        .execute(&db)
        .await;
    assert!(second.is_err());
}

// SMTP settings (#472): stored, with config/env first, else unset.

const STORED_PASSWORD: &str = "stored-smtp-password-that-must-not-leak";

fn smtp(server: &str, password: &str) -> SmtpSettings {
    SmtpSettings {
        server: server.into(),
        user: "cup@example.org".into(),
        password: password.into(),
    }
}

#[tokio::test]
async fn smtp_settings_can_be_stored_replaced_and_cleared() {
    let db = in_memory_migrated().await;
    assert_eq!(system_settings::get(&db).await.unwrap().smtp(), None);
    system_settings::set_smtp(&db, Some(&smtp("smtp.one.example", "a")))
        .await
        .unwrap();
    system_settings::set_smtp(&db, Some(&smtp("smtp.two.example", "b")))
        .await
        .unwrap();
    assert_eq!(
        system_settings::get(&db).await.unwrap().smtp(),
        Some(smtp("smtp.two.example", "b"))
    );
    system_settings::set_smtp(&db, None).await.unwrap();
    assert_eq!(system_settings::get(&db).await.unwrap().smtp(), None);
}

#[tokio::test]
async fn the_database_refuses_partly_set_smtp_settings() {
    let db = in_memory_migrated().await;
    let partly = sqlx::query("UPDATE system_settings SET smtp_server = 'smtp.example.org'")
        .execute(&db)
        .await;
    assert!(partly.is_err());
}

#[tokio::test]
async fn the_debug_output_hides_the_smtp_password() {
    let db = in_memory_migrated().await;
    system_settings::set_smtp(&db, Some(&smtp("smtp.example.org", STORED_PASSWORD)))
        .await
        .unwrap();
    let settings = system_settings::get(&db).await.unwrap();
    assert!(!format!("{settings:?}").contains(STORED_PASSWORD));
    assert!(!format!("{:?}", settings.smtp()).contains(STORED_PASSWORD));
}

#[tokio::test]
async fn configured_smtp_beats_stored_beats_unset() {
    let db = in_memory_migrated().await;
    let configured = smtp("smtp.config.example", "from-config");
    // Unset.
    assert_eq!(
        system_settings::effective_smtp(&db, None).await.unwrap(),
        None
    );
    // Stored.
    let stored = smtp("smtp.stored.example", "from-db");
    system_settings::set_smtp(&db, Some(&stored)).await.unwrap();
    assert_eq!(
        system_settings::effective_smtp(&db, None).await.unwrap(),
        Some(stored.clone())
    );
    // Configured wins, and nothing is copied into the database.
    assert_eq!(
        system_settings::effective_smtp(&db, Some(&configured))
            .await
            .unwrap(),
        Some(configured)
    );
    assert_eq!(
        system_settings::get(&db).await.unwrap().smtp(),
        Some(stored)
    );
}

#[tokio::test]
async fn the_mail_handle_follows_the_stored_settings_without_a_restart() {
    let db = in_memory_migrated().await;
    let handle = MailHandle::new(ReloadableSqlite::new(db.clone(), String::new()), None);
    assert!(matches!(
        handle.mailer().await,
        Err(MailUnavailable::NotConfigured)
    ));
    system_settings::set_smtp(&db, Some(&smtp("smtp://127.0.0.1:1", "x")))
        .await
        .unwrap();
    assert!(handle.mailer().await.is_ok());
    system_settings::set_smtp(&db, None).await.unwrap();
    assert!(matches!(
        handle.mailer().await,
        Err(MailUnavailable::NotConfigured)
    ));
}

#[tokio::test]
async fn the_mail_handle_prefers_the_configured_settings() {
    let db = in_memory_migrated().await;
    system_settings::set_smtp(&db, Some(&smtp("smtp.stored.example", "db")))
        .await
        .unwrap();
    let configured = smtp("smtp.config.example", "cfg");
    let handle = MailHandle::new(
        ReloadableSqlite::new(db, String::new()),
        Some(configured.clone()),
    );
    assert_eq!(handle.effective().await.unwrap(), Some(configured));
}

#[tokio::test]
async fn the_query_says_whether_smtp_is_configured_and_nothing_else() {
    let db = in_memory_migrated().await;
    let app = TestApp::without_smtp(db.clone()).await;
    let unset = app.get("/api/query/get_smtp_configured", None).await;
    assert_eq!(unset.body, serde_json::json!({ "configured": false }));

    system_settings::set_smtp(&db, Some(&smtp("smtp.example.org", STORED_PASSWORD)))
        .await
        .unwrap();
    let stored = app.get("/api/query/get_smtp_configured", None).await;
    assert_eq!(stored.body, serde_json::json!({ "configured": true }));
    assert!(!stored.body.to_string().contains(STORED_PASSWORD));
    let status = app.get("/api/query/get_system_status", None).await;
    assert!(!status.body.to_string().contains(STORED_PASSWORD));

    let configured = TestApp::with_configured_smtp(
        in_memory_migrated().await,
        smtp("smtp.example.org", "from-config"),
    )
    .await;
    let reply = configured.get("/api/query/get_smtp_configured", None).await;
    assert_eq!(reply.body, serde_json::json!({ "configured": true }));
}

#[tokio::test]
async fn a_mail_without_smtp_fails_with_a_clear_message_and_no_secret() {
    let db = in_memory_migrated().await;
    let app = TestApp::without_smtp(db).await;
    app.create_user("Max Müller", false).await;
    let reply = app
        .post(
            "/api/command/request_password_reset",
            serde_json::json!({ "email": common::email_for("Max Müller") }),
            None,
        )
        .await;
    assert!(reply.status.is_server_error(), "{:?}", reply.body);
    assert!(reply.body.to_string().contains("nicht eingerichtet"));
}

mod extractors {
    use std::sync::Arc;

    use axum::{
        Extension, Router,
        body::Body,
        http::{Request, StatusCode},
        routing::get,
    };
    use einrad_server::mailer::{MailHandle, Mailer};
    use tower::ServiceExt;

    use super::*;

    async fn needs_mail(_mailer: Mailer) -> &'static str {
        "mail"
    }

    async fn may_have_mail(mailer: Option<Mailer>) -> &'static str {
        if mailer.is_some() { "some" } else { "none" }
    }

    async fn call(db: &sqlx::SqlitePool, path: &str) -> (StatusCode, String) {
        let handle = MailHandle::new(ReloadableSqlite::new(db.clone(), String::new()), None);
        let router = Router::new()
            .route("/needs", get(needs_mail))
            .route("/may", get(may_have_mail))
            .layer(Extension(Arc::new(handle)));
        let reply = router
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = reply.status();
        let body = axum::body::to_bytes(reply.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn the_mailer_extractor_refuses_without_smtp_and_follows_the_settings() {
        let db = in_memory_migrated().await;
        let (status, body) = call(&db, "/needs").await;
        assert!(status.is_server_error(), "{status}");
        assert!(body.contains("nicht eingerichtet"), "{body}");

        system_settings::set_smtp(&db, Some(&smtp("smtp://127.0.0.1:1", "x")))
            .await
            .unwrap();
        assert_eq!(call(&db, "/needs").await, (StatusCode::OK, "mail".into()));
    }

    #[tokio::test]
    async fn the_optional_mailer_is_none_without_smtp_and_rejects_broken_settings() {
        let db = in_memory_migrated().await;
        assert_eq!(call(&db, "/may").await, (StatusCode::OK, "none".into()));

        system_settings::set_smtp(&db, Some(&smtp("smtp://127.0.0.1:1", "x")))
            .await
            .unwrap();
        assert_eq!(call(&db, "/may").await, (StatusCode::OK, "some".into()));

        // A server that is set but unusable is an error, not "no mail".
        system_settings::set_smtp(&db, Some(&smtp("smtp://localhost:notaport", "x")))
            .await
            .unwrap();
        let (status, _) = call(&db, "/may").await;
        assert!(status.is_server_error(), "{status}");
    }
}
