//! The JWT secret lives in the database's system settings (ADR 0028): a value
//! from the CLI, the environment or the config file updates it, otherwise the
//! stored value is used.

mod common;

use common::in_memory_migrated;
use einrad_server::{
    config::{CliArgs, ConfigFile},
    system_settings,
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
