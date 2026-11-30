//! The JWT secret lives in the database's system settings (ADR 0028): a value
//! from the CLI, the environment or the config file updates it, otherwise the
//! stored value is used.

mod common;

use common::in_memory_migrated;
use einrad_server::{
    config::{CliArgs, ConfigFile},
    system_settings::{self, JWT_SECRET},
};

fn file_with_secret(secret: &str) -> ConfigFile {
    ConfigFile::parse(&format!("[auth]\njwt_secret = \"{secret}\"")).unwrap()
}

#[tokio::test]
async fn a_setting_can_be_stored_and_replaced() {
    let db = in_memory_migrated().await;
    assert_eq!(system_settings::get(&db, JWT_SECRET).await.unwrap(), None);
    system_settings::set(&db, JWT_SECRET, "first")
        .await
        .unwrap();
    system_settings::set(&db, JWT_SECRET, "second")
        .await
        .unwrap();
    assert_eq!(
        system_settings::get(&db, JWT_SECRET)
            .await
            .unwrap()
            .as_deref(),
        Some("second")
    );
}

#[tokio::test]
async fn the_environment_updates_the_stored_secret() {
    let db = in_memory_migrated().await;
    system_settings::set(&db, JWT_SECRET, "old").await.unwrap();
    let cli = CliArgs {
        jwt_secret: Some("from-env".into()),
        ..Default::default()
    };
    let effective = system_settings::resolve_jwt_secret(&db, cli, &ConfigFile::default())
        .await
        .unwrap();
    assert_eq!(effective.jwt_secret.as_deref(), Some("from-env"));
    assert_eq!(
        system_settings::get(&db, JWT_SECRET)
            .await
            .unwrap()
            .as_deref(),
        Some("from-env")
    );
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
    assert_eq!(
        system_settings::get(&db, JWT_SECRET)
            .await
            .unwrap()
            .as_deref(),
        Some("from-file")
    );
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
    system_settings::set(&db, JWT_SECRET, "stored")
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
    system_settings::set(&db, JWT_SECRET, "stored")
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
    assert_eq!(system_settings::get(&db, JWT_SECRET).await.unwrap(), None);
}
