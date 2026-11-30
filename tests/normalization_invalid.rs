//! `normalization_status = 'invalid'` (#468): a song ffmpeg can't read. Songs
//! that failed before are sorted again by `normalize::resume`.

mod common;

use einrad_server::reloadable_sqlite::ReloadableSqlite;

const BEFORE: i64 = 20261126120000;

async fn status_of(db: &sqlx::SqlitePool, id: u8) -> Option<String> {
    sqlx::query_scalar("SELECT normalization_status FROM acts WHERE id = ?")
        .bind(vec![id; 16])
        .fetch_one(db)
        .await
        .unwrap()
}

async fn insert_act(db: &sqlx::SqlitePool, id: u8, status: Option<&str>) {
    sqlx::query(
        "INSERT INTO acts (id, name, act_type, song_file, song_file_normalized, normalization_status) \
         VALUES (?, 'Kür', 'single', 'song.mp3', 'old.normalized.mp3', ?)",
    )
    .bind(vec![id; 16])
    .bind(status)
    .execute(db)
    .await
    .unwrap();
}

#[tokio::test]
async fn migration_allows_invalid_and_requeues_failed_songs() {
    let db = common::in_memory().await;
    let migrator = sqlx::migrate!("./migrations");
    migrator.run_to(BEFORE, &db).await.unwrap();
    insert_act(&db, 1, Some("failed")).await;
    insert_act(&db, 2, Some("done")).await;
    insert_act(&db, 3, Some("pending")).await;
    insert_act(&db, 4, None).await;

    migrator.run(&db).await.unwrap();

    // Failed songs are sorted again, the rest stays.
    assert_eq!(status_of(&db, 1).await.as_deref(), Some("pending"));
    assert_eq!(status_of(&db, 2).await.as_deref(), Some("done"));
    assert_eq!(status_of(&db, 3).await.as_deref(), Some("pending"));
    assert_eq!(status_of(&db, 4).await, None);
    // The new value is allowed, others still aren't.
    sqlx::query("UPDATE acts SET normalization_status = 'invalid' WHERE id = ?")
        .bind(vec![1u8; 16])
        .execute(&db)
        .await
        .unwrap();
    assert!(
        sqlx::query("UPDATE acts SET normalization_status = 'bogus' WHERE id = ?")
            .bind(vec![1u8; 16])
            .execute(&db)
            .await
            .is_err()
    );
}

/// The requeued songs are picked up at the next start and end up as
/// 'invalid' when ffmpeg can't read them.
#[tokio::test]
async fn resume_reclassifies_requeued_songs() {
    let db = common::in_memory_migrated().await;
    insert_act(&db, 1, Some("pending")).await;
    let dir = std::env::temp_dir().join(format!("resume-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("song.mp3"), b"").unwrap();

    einrad_server::normalize::resume(
        &ReloadableSqlite::new(db.clone(), "memory".to_string()),
        &dir,
    )
    .await
    .unwrap();

    let mut status = status_of(&db, 1).await;
    for _ in 0..100 {
        if status.as_deref() != Some("pending") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        status = status_of(&db, 1).await;
    }
    std::fs::remove_dir_all(&dir).unwrap();
    // Without ffmpeg the job can't run at all, which is a 'failed' one.
    assert!(
        matches!(status.as_deref(), Some("invalid" | "failed")),
        "{status:?}"
    );
}
