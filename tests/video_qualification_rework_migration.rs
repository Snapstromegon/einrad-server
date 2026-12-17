//! The video qualification rework: the single mode becomes separate settings,
//! downloads move to the system settings, and Nextcloud profiles and share
//! roots get a scope.

mod common;

use sqlx::SqlitePool;

const BEFORE: i64 = 20261216120000;

async fn exec(db: &SqlitePool, sql: &str) {
    sqlx::query(sqlx::AssertSqlSafe(sql.to_string()))
        .execute(db)
        .await
        .unwrap_or_else(|e| panic!("{sql}: {e}"));
}

async fn settings(db: &SqlitePool) -> (bool, String, bool) {
    sqlx::query_as("SELECT enabled, submission, club_tracking FROM video_qualification_settings")
        .fetch_one(db)
        .await
        .unwrap()
}

async fn downloads(db: &SqlitePool) -> bool {
    sqlx::query_scalar("SELECT video_downloads FROM system_settings")
        .fetch_one(db)
        .await
        .unwrap()
}

#[tokio::test]
async fn each_old_mode_becomes_its_settings_and_the_down_migration_maps_back() {
    // (old mode, enabled, submission, club_tracking, video_downloads, mode after a round trip)
    let cases = [
        ("off", false, "upload_auto_mail", false, false, "off"),
        (
            "link_to_form",
            true,
            "club_mail",
            false,
            false,
            "link_to_form",
        ),
        (
            "link_tracking",
            true,
            "upload_auto_mail",
            true,
            false,
            "link_tracking",
        ),
        ("on", true, "upload_auto_mail", true, true, "on"),
        (
            "on_without_rep_mail",
            true,
            "upload_auto_mail",
            true,
            true,
            "on",
        ),
    ];
    for (mode, enabled, submission, tracking, download, back) in cases {
        let db = common::in_memory().await;
        let migrator = sqlx::migrate!("./migrations");
        migrator.run_to(BEFORE, &db).await.unwrap();
        exec(
            &db,
            &format!("UPDATE video_qualification_settings SET mode = '{mode}'"),
        )
        .await;

        migrator.run(&db).await.unwrap();
        assert_eq!(
            settings(&db).await,
            (enabled, submission.to_string(), tracking),
            "{mode}"
        );
        assert_eq!(downloads(&db).await, download, "{mode}");

        migrator.undo(&db, BEFORE).await.unwrap();
        let restored: String = sqlx::query_scalar("SELECT mode FROM video_qualification_settings")
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(restored, back, "{mode}");
    }
}

#[tokio::test]
async fn existing_profiles_and_share_roots_become_event_level() {
    let db = common::in_memory().await;
    let migrator = sqlx::migrate!("./migrations");
    migrator.run_to(BEFORE, &db).await.unwrap();
    exec(
        &db,
        "INSERT INTO nextcloud_profiles (id, name, instance_url, username, app_password)
         VALUES (x'01', 'Verband', 'https://cloud.example.org', 'reader', 'pw')",
    )
    .await;
    exec(
        &db,
        "INSERT INTO video_share_roots (id, instance_url, share_token, profile_id, folder_path)
         VALUES (x'02', 'https://cloud.example.org', 'tok', x'01', 'Videos'),
                (x'03', 'https://cloud.example.org', 'other', NULL, NULL)",
    )
    .await;

    migrator.run(&db).await.unwrap();

    let profiles: Vec<(String, String)> =
        sqlx::query_as("SELECT scope, name FROM nextcloud_profiles")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(profiles, [("event".to_string(), "Verband".to_string())]);
    let roots: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT scope, profile_scope FROM video_share_roots ORDER BY id")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(
        roots,
        [
            ("event".to_string(), Some("event".to_string())),
            ("event".to_string(), None)
        ]
    );

    // The database enforces the scopes.
    exec(
        &db,
        "INSERT INTO nextcloud_profiles (id, scope, name, instance_url, username, app_password)
         VALUES (x'04', 'system', 'Verband', 'https://cloud.example.org', 'reader', 'pw')",
    )
    .await;
    let insert_root = |scope: &str, profile: &str, profile_scope: &str| {
        let sql = format!(
            "INSERT INTO video_share_roots
                (id, scope, instance_url, share_token, profile_id, profile_scope, folder_path)
             VALUES (randomblob(16), '{scope}', 'https://x.example.org', hex(randomblob(4)),
                     {profile}, {profile_scope}, 'Videos')"
        );
        let db = db.clone();
        async move {
            sqlx::query(sqlx::AssertSqlSafe(sql))
                .execute(&db)
                .await
                .is_ok()
        }
    };
    // An event root may use a system profile, a system root only a system one.
    assert!(insert_root("event", "x'04'", "'system'").await);
    assert!(insert_root("system", "x'04'", "'system'").await);
    assert!(!insert_root("system", "x'01'", "'event'").await);
    // The scope must be the profile's, and comes with the profile.
    assert!(!insert_root("event", "x'01'", "'system'").await);
    assert!(!insert_root("event", "x'01'", "NULL").await);
    assert!(!insert_root("event", "NULL", "'event'").await);

    migrator.undo(&db, BEFORE).await.unwrap();
    let left: Vec<String> = sqlx::query_scalar("SELECT name FROM nextcloud_profiles")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(left, ["Verband"]);
}
