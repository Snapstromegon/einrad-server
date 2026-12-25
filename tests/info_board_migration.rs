//! The migration to info board states (ADR 0041): the board keeps showing what
//! it showed, and ids are never used again.

mod common;

use sqlx::SqlitePool;

const BEFORE: i64 = 20261223220000;

async fn exec(db: &SqlitePool, sql: &'static str) {
    sqlx::query(sql)
        .execute(db)
        .await
        .unwrap_or_else(|e| panic!("{sql}: {e}"));
}

async fn texts(db: &SqlitePool, sql: &'static str) -> Vec<String> {
    sqlx::query_scalar(sql).fetch_all(db).await.unwrap()
}

/// Every kind of row: a start block, custom entries with and without photos,
/// an act, a break, a finalist and a rerun slot. The last entry and the last
/// slot are deleted again.
async fn before() -> (SqlitePool, sqlx::migrate::Migrator) {
    let db = common::in_memory().await;
    let migrator = sqlx::migrate!("./migrations");
    migrator.run_to(BEFORE, &db).await.unwrap();
    for sql in [
        "INSERT INTO acts (id, name, act_type) VALUES (x'01', 'Max Müller', 'single')",
        "INSERT INTO heats (id, name, code) VALUES (x'02', 'Einzel EM', 'E EM')",
        "INSERT INTO timeplan (id, kind, position) VALUES (1, 'acts', 1)",
        "INSERT INTO timeplan (id, kind, label, duration_seconds, position, show_photos) VALUES \
         (2, 'custom', 'Siegerehrung', 600, 2, TRUE), (3, 'custom', 'Ansprache', 300, 3, FALSE), \
         (9, 'custom', 'weg', 60, 4, TRUE)",
        "DELETE FROM timeplan WHERE id = 9",
        "INSERT INTO timeplan_slots (id, timeplan_id, position, act_id) VALUES (1, 1, 0, x'01')",
        "INSERT INTO timeplan_slots (id, timeplan_id, position, label, duration_seconds) \
         VALUES (2, 1, 1, 'Umbau', 300)",
        "INSERT INTO timeplan_slots (id, timeplan_id, position, heat_id, number) \
         VALUES (3, 1, 2, x'02', 1)",
        "INSERT INTO timeplan_slots (id, timeplan_id, position, act_id, rerun, started_at, music_started_at) \
         VALUES (4, 1, 3, x'01', TRUE, '2027-06-05 10:00:00', '2027-06-05 10:00:01')",
        "INSERT INTO timeplan_slots (id, timeplan_id, position, label, duration_seconds) \
         VALUES (8, 1, 4, 'weg', 60)",
        "DELETE FROM timeplan_slots WHERE id = 8",
    ] {
        exec(&db, sql).await;
    }
    (db, migrator)
}

const SLOTS: &str = "SELECT json_array(id, timeplan_id, position, hex(act_id), label, \
     duration_seconds, hex(heat_id), number, rerun, started_at, music_started_at) \
     FROM timeplan_slots ORDER BY id";

#[tokio::test]
async fn existing_rows_keep_what_the_board_shows_and_down_gives_show_photos_back() {
    let (db, migrator) = before().await;
    let slots = texts(&db, SLOTS).await;
    // It reads the rebuilt slots, and belongs to other migrations.
    let view = "SELECT sql FROM sqlite_master WHERE name = 'view_video_playback'";
    let playback = texts(&db, view).await;
    assert_eq!(playback.len(), 1);

    migrator.run(&db).await.unwrap();

    assert_eq!(texts(&db, SLOTS).await, slots);
    assert_eq!(texts(&db, view).await, playback);
    let states = "SELECT COALESCE(s.name, '-') FROM timeplan t \
         LEFT JOIN info_board_states s ON s.id = t.info_board_state_id ORDER BY t.id";
    assert_eq!(texts(&db, states).await, ["-", "Siegerehrung", "Nur Uhr"]);
    let states = "SELECT COALESCE(s.name, '-') FROM timeplan_slots t \
         LEFT JOIN info_board_states s ON s.id = t.info_board_state_id ORDER BY t.id";
    assert_eq!(texts(&db, states).await, ["-", "Countdown", "-", "-"]);
    // Ids of deleted rows stay used.
    let next = "SELECT name || ' ' || seq FROM sqlite_sequence \
         WHERE name LIKE 'timeplan%' ORDER BY name";
    assert_eq!(texts(&db, next).await, ["timeplan 9", "timeplan_slots 8"]);

    migrator.undo(&db, BEFORE).await.unwrap();
    assert_eq!(texts(&db, SLOTS).await, slots);
    assert_eq!(texts(&db, view).await, playback);
    let photos = "SELECT CAST(show_photos AS TEXT) FROM timeplan ORDER BY id";
    assert_eq!(texts(&db, photos).await, ["1", "1", "0"]);
    assert_eq!(texts(&db, next).await, ["timeplan 9", "timeplan_slots 8"]);
}

/// States made before the switches keep showing name and sidebar, and down
/// takes only the switches away.
#[tokio::test]
async fn existing_states_show_name_and_sidebar() {
    const STATES_ONLY: i64 = 20261224120000;
    let db = common::in_memory().await;
    let migrator = sqlx::migrate!("./migrations");
    migrator.run_to(STATES_ONLY, &db).await.unwrap();
    exec(
        &db,
        "INSERT INTO info_board_states (id, name, mode) VALUES (x'05', 'Eigener', 'together')",
    )
    .await;

    migrator.run(&db).await.unwrap();

    let flags = "SELECT DISTINCT show_name || ' ' || show_sidebar FROM info_board_states";
    assert_eq!(texts(&db, flags).await, ["1 1"]);
    let refused = sqlx::query("UPDATE info_board_states SET show_sidebar = 2")
        .execute(&db)
        .await;
    assert!(refused.is_err());

    migrator.undo(&db, STATES_ONLY).await.unwrap();
    let names = "SELECT name FROM info_board_states WHERE id = x'05'";
    assert_eq!(texts(&db, names).await, ["Eigener"]);
}
