//! The Admin role split (#523): existing admins become system admins, and the
//! down migration folds both new roles back into admin.

mod common;

use sqlx::SqlitePool;

const BEFORE: i64 = 20261202120000;

async fn exec(db: &SqlitePool, sql: &str) {
    sqlx::query(sqlx::AssertSqlSafe(sql.to_string()))
        .execute(db)
        .await
        .unwrap_or_else(|e| panic!("{sql}: {e}"));
}

async fn roles(db: &SqlitePool, user: &str) -> Vec<String> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT role FROM user_roles WHERE user_id = {user} ORDER BY role"
    )))
    .fetch_all(db)
    .await
    .unwrap()
}

async fn log_roles(db: &SqlitePool) -> String {
    sqlx::query_scalar("SELECT roles FROM booking_log")
        .fetch_one(db)
        .await
        .unwrap()
}

#[tokio::test]
async fn admins_become_system_admins_and_the_down_migration_restores_admin() {
    let db = common::in_memory().await;
    let migrator = sqlx::migrate!("./migrations");
    migrator.run_to(BEFORE, &db).await.unwrap();
    for sql in [
        "INSERT INTO users (id, email, email_verified, name, password) VALUES \
         (x'11', 'max@example.org', TRUE, 'Max Müller', 'x'), \
         (x'12', 'erika@example.org', TRUE, 'Erika Mustermann', 'x')",
        "INSERT INTO user_roles (user_id, role) VALUES \
         (x'11', 'admin'), (x'11', 'treasurer'), (x'12', 'jury_lead')",
        "INSERT INTO booking_log (booking_id, at, roles, action) \
         VALUES (x'30', '2027-03-01T10:00:00Z', '[\"admin\",\"treasurer\"]', 'created')",
    ] {
        exec(&db, sql).await;
    }

    migrator.run(&db).await.unwrap();

    assert_eq!(roles(&db, "x'11'").await, ["system_admin", "treasurer"]);
    assert_eq!(roles(&db, "x'12'").await, ["jury_lead"]);
    assert_eq!(log_roles(&db).await, r#"["system_admin","treasurer"]"#);
    assert!(
        sqlx::query("INSERT INTO user_roles (user_id, role) VALUES (x'12', 'admin')")
            .execute(&db)
            .await
            .is_err()
    );

    exec(
        &db,
        "INSERT INTO user_roles (user_id, role) VALUES (x'12', 'organizer'), (x'11', 'organizer')",
    )
    .await;
    migrator.undo(&db, BEFORE).await.unwrap();

    assert_eq!(roles(&db, "x'11'").await, ["admin", "treasurer"]);
    assert_eq!(roles(&db, "x'12'").await, ["admin", "jury_lead"]);
    assert_eq!(log_roles(&db).await, r#"["admin","treasurer"]"#);
}
