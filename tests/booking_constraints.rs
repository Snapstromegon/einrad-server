//! The database refuses bookings and log entries the code never writes
//! (#419): a zero amount, a date that is none, JSON that is none.

mod common;

use einrad_server::ids::{BookingId, ClubId, UserId};
use sqlx::SqlitePool;

/// The last migration before the constraints.
const BEFORE: i64 = 20261201120000;

async fn club(db: &SqlitePool) -> ClubId {
    let owner = UserId::new();
    sqlx::query(
        "INSERT INTO users (id, email, email_verification, name, password) VALUES (?, 'max@cup.test', 'verified', 'Max Müller', 'x')",
    )
    .bind(owner)
    .execute(db)
    .await
    .unwrap();
    let club = ClubId::new();
    sqlx::query("INSERT INTO clubs (id, name, owner_id) VALUES (?, 'RSV', ?)")
        .bind(club)
        .bind(owner)
        .execute(db)
        .await
        .unwrap();
    club
}

async fn insert_booking(db: &SqlitePool, amount: f64, date: &str) -> sqlx::Result<BookingId> {
    let id = BookingId::new();
    sqlx::query("INSERT INTO bookings (id, amount, date) VALUES (?, ?, ?)")
        .bind(id)
        .bind(amount)
        .bind(date)
        .execute(db)
        .await?;
    Ok(id)
}

async fn insert_log(
    db: &SqlitePool,
    roles: &str,
    before: Option<&str>,
    after: Option<&str>,
    waiver: Option<&str>,
) -> sqlx::Result<()> {
    let booking_id = waiver.is_none().then(BookingId::new);
    sqlx::query(
        "INSERT INTO booking_log (booking_id, at, roles, action, before, after, waiver) \
         VALUES (?, '2027-03-01T10:00:00Z', ?, 'edited', ?, ?, ?)",
    )
    .bind(booking_id)
    .bind(roles)
    .bind(before)
    .bind(after)
    .bind(waiver)
    .execute(db)
    .await
    .map(|_| ())
}

#[tokio::test]
async fn a_booking_needs_an_amount_and_a_real_date() {
    let db = common::in_memory_migrated().await;
    assert!(insert_booking(&db, 45.0, "2027-03-01").await.is_ok());
    assert!(insert_booking(&db, -20.3, "2027-03-01").await.is_ok());
    assert!(insert_booking(&db, 0.0, "2027-03-01").await.is_err());
    assert!(insert_booking(&db, 45.0, "not a date").await.is_err());
    assert!(insert_booking(&db, 45.0, "2027-02-30").await.is_err());

    let id = insert_booking(&db, 45.0, "2027-03-02").await.unwrap();
    let zero = sqlx::query("UPDATE bookings SET amount = 0 WHERE id = ?")
        .bind(id)
        .execute(&db)
        .await;
    assert!(zero.is_err());
    let date = sqlx::query("UPDATE bookings SET date = '1.3.2027' WHERE id = ?")
        .bind(id)
        .execute(&db)
        .await;
    assert!(date.is_err());
}

#[tokio::test]
async fn a_log_entry_holds_valid_json_or_null() {
    let db = common::in_memory_migrated().await;
    let booking = r#"{"amount":45.0}"#;
    assert!(
        insert_log(&db, "[]", None, Some(booking), None)
            .await
            .is_ok()
    );
    assert!(
        insert_log(&db, r#"["treasurer"]"#, Some(booking), None, None)
            .await
            .is_ok()
    );
    assert!(insert_log(&db, "[]", None, None, Some("{}")).await.is_ok());
    assert!(insert_log(&db, "[", None, None, None).await.is_err());
    assert!(insert_log(&db, "[]", Some("{"), None, None).await.is_err());
    assert!(
        insert_log(&db, "[]", None, Some("nope"), None)
            .await
            .is_err()
    );
    assert!(insert_log(&db, "[]", None, None, Some("{")).await.is_err());
}

#[tokio::test]
async fn the_migration_keeps_existing_bookings_and_their_log() {
    let db = common::in_memory().await;
    let migrator = sqlx::migrate!();
    migrator.run_to(BEFORE, &db).await.unwrap();
    let club = club(&db).await;
    let booking = BookingId::new();
    sqlx::query(
        "INSERT INTO bookings (id, amount, date, note, club_id) VALUES (?, 45.5, '2027-03-01', 'Überweisung', ?)",
    )
    .bind(booking)
    .bind(club)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO booking_log (booking_id, at, user_name, roles, action, after) \
         VALUES (?, '2027-03-01T10:00:00Z', 'Max Müller', '[\"treasurer\"]', 'created', '{\"amount\":45.5}')",
    )
    .bind(booking)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO booking_log (at, action, waiver) VALUES ('2027-03-02T10:00:00Z', 'waived', '{}')",
    )
    .execute(&db)
    .await
    .unwrap();

    migrator.run(&db).await.unwrap();

    let row: (BookingId, f64, String, String, Option<ClubId>, bool) =
        sqlx::query_as("SELECT id, amount, date, note, club_id, ignored FROM bookings")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(
        row,
        (
            booking,
            45.5,
            "2027-03-01".into(),
            "Überweisung".into(),
            Some(club),
            false
        )
    );
    let log: Vec<(i64, Option<BookingId>, String, String)> =
        sqlx::query_as("SELECT id, booking_id, action, roles FROM booking_log ORDER BY id")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(log.len(), 2);
    assert_eq!(log[0].1, Some(booking));
    assert_eq!(log[0].2, "created");
    assert_eq!(log[0].3, r#"["treasurer"]"#);
    assert_eq!(log[1].1, None);
    assert_eq!(log[1].2, "waived");
    let indexed: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bookings WHERE club_id = ?")
        .bind(club)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(indexed, 1);
}
