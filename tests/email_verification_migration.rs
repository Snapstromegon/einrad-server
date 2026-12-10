//! The three-state email verification (#474): the boolean becomes `pending` or
//! `verified`, and the down migration folds `skipped` back into unverified.

mod common;

use sqlx::SqlitePool;

const BEFORE: i64 = 20261206120000;

async fn status(db: &SqlitePool, user: &str) -> String {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT email_verification FROM users WHERE id = {user}"
    )))
    .fetch_one(db)
    .await
    .unwrap()
}

async fn verified(db: &SqlitePool, user: &str) -> bool {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT email_verified FROM users WHERE id = {user}"
    )))
    .fetch_one(db)
    .await
    .unwrap()
}

#[tokio::test]
async fn the_boolean_becomes_a_status_and_the_down_migration_restores_it() {
    let db = common::in_memory().await;
    let migrator = sqlx::migrate!("./migrations");
    migrator.run_to(BEFORE, &db).await.unwrap();
    sqlx::query(
        "INSERT INTO users (id, email, email_verified, name, password) VALUES \
         (x'11', 'max@example.org', TRUE, 'Max Müller', 'x'), \
         (x'12', 'erika@example.org', FALSE, 'Erika Mustermann', 'x')",
    )
    .execute(&db)
    .await
    .unwrap();

    migrator.run(&db).await.unwrap();

    assert_eq!(status(&db, "x'11'").await, "verified");
    assert_eq!(status(&db, "x'12'").await, "pending");

    sqlx::query("UPDATE users SET email_verification = 'skipped' WHERE id = x'12'")
        .execute(&db)
        .await
        .unwrap();
    migrator.undo(&db, BEFORE).await.unwrap();

    assert!(verified(&db, "x'11'").await);
    assert!(!verified(&db, "x'12'").await);
}

#[tokio::test]
async fn the_status_rejects_other_values() {
    let db = common::in_memory_migrated().await;
    for (id, value, ok) in [
        ("x'11'", "pending", true),
        ("x'12'", "verified", true),
        ("x'13'", "skipped", true),
        ("x'14'", "unknown", false),
    ] {
        let result = sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO users (id, email, email_verification, name, password) \
             VALUES ({id}, '{value}@example.org', '{value}', '{value}', 'x')"
        )))
        .execute(&db)
        .await;
        assert_eq!(result.is_ok(), ok, "{value}");
    }
}
