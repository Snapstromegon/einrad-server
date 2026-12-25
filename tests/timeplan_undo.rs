//! Integration tests for moving a timeplan entry and taking the last change of
//! the timeplan back (ADR 0047).

mod common;

use axum::http::StatusCode;
use common::{TestApp, TestResponse};
use einrad_server::ids::{ActId, ClubId};
use serde_json::{Value, json};
use sqlx::Row;

const DAY1: &str = "2026-04-18T09:00:00Z";
const DAY2: &str = "2026-04-19T09:00:00Z";

struct Setup {
    app: TestApp,
    admin: String,
    owner: String,
    club_id: ClubId,
}

async fn setup() -> Setup {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    let (owner, club_id) = app.create_club_owner("Max Müller", "RSV").await;
    sqlx::query("DELETE FROM timeplan")
        .execute(&app.db)
        .await
        .unwrap();
    Setup {
        app,
        admin,
        owner,
        club_id,
    }
}

impl Setup {
    async fn post(&self, command: &str, body: Value) -> TestResponse {
        self.app
            .post(&format!("/api/command/{command}"), body, Some(&self.admin))
            .await
    }

    async fn ok(&self, command: &str, body: Value) -> Value {
        let response = self.post(command, body).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        response.body
    }

    async fn refused(&self, command: &str, body: Value, message: &str) {
        let before = self.dump().await;
        let response = self.post(command, body).await;
        assert_eq!(response.status, StatusCode::CONFLICT, "{:?}", response.body);
        assert!(
            response.body.to_string().contains(message),
            "expected „{message}“ in {:?}",
            response.body
        );
        assert_eq!(self.dump().await, before);
    }

    async fn act(&self, firstname: &str) -> ActId {
        self.app
            .add_single_act(&self.owner, self.club_id, firstname)
            .await
    }

    async fn add(&self, mut body: Value) -> i64 {
        body.as_object_mut()
            .unwrap()
            .entry("earliest_start_time")
            .or_insert(Value::Null);
        self.ok("add_timeplan_entry", body).await["id"]
            .as_i64()
            .unwrap()
    }

    async fn block(&self, category: &str, start: Option<&str>) -> i64 {
        let category_id = self.app.category_id(category).await;
        self.add(json!({ "category_id": category_id, "earliest_start_time": start }))
            .await
    }

    async fn pause(&self, label: &str) -> i64 {
        self.add(json!({ "label": label, "duration_seconds": 600 }))
            .await
    }

    async fn columns(&self, table: &str) -> Vec<String> {
        sqlx::query_scalar("SELECT name FROM pragma_table_info(?)")
            .bind(table)
            .fetch_all(&self.app.db)
            .await
            .unwrap()
    }

    /// Every column of every row of both tables, as SQL literals.
    async fn dump(&self) -> Vec<String> {
        let mut rows = vec![];
        for table in ["timeplan", "timeplan_slots"] {
            let columns = self
                .columns(table)
                .await
                .iter()
                .map(|c| format!("'{c}=' || quote(\"{c}\")"))
                .collect::<Vec<_>>()
                .join(" || ', ' || ");
            let sql = format!("SELECT {columns} FROM {table} ORDER BY id");
            for row in sqlx::query(sqlx::AssertSqlSafe(sql))
                .fetch_all(&self.app.db)
                .await
                .unwrap()
            {
                rows.push(format!("{table}: {}", row.get::<String, _>(0)));
            }
        }
        rows
    }

    /// Runs the change, checks that it changed something, takes it back and
    /// checks that everything is as before.
    async fn undone(&self, command: &str, body: Value) {
        let before = self.dump().await;
        self.ok(command, body).await;
        assert_ne!(self.dump().await, before, "{command} changed nothing");
        self.ok("undo_timeplan_change", json!(null)).await;
        assert_eq!(self.dump().await, before, "{command}");
    }

    /// `(id, earliest start)` in order.
    async fn starts(&self) -> Vec<(i64, Option<String>)> {
        sqlx::query_as(
            "SELECT id, strftime('%Y-%m-%dT%H:%M:%SZ', earliest_start_time)
            FROM timeplan ORDER BY position, id",
        )
        .fetch_all(&self.app.db)
        .await
        .unwrap()
    }
}

fn move_entry(id: i64, before_id: Option<i64>) -> Value {
    json!({ "id": id, "before_id": before_id, "opens_day": false })
}

#[tokio::test]
async fn a_move_takes_the_days_start_with_the_place() {
    let s = setup().await;
    let first = s.block("EWU13", Some(DAY1)).await;
    let lunch = s.pause("Mittagessen").await;
    let second = s.block("EMU13", Some(DAY2)).await;
    let awards = s.pause("Siegerehrung").await;

    let changed = s
        .ok("move_timeplan_entry", move_entry(second, Some(lunch)))
        .await;
    assert_eq!(changed["changed"], true);
    assert_eq!(
        s.starts().await,
        [
            (first, Some(DAY1.to_string())),
            (second, None),
            (lunch, None),
            (awards, Some(DAY2.to_string())),
        ]
    );
}

#[tokio::test]
async fn a_move_of_nothing_keeps_the_last_change() {
    let s = setup().await;
    let first = s.pause("Eröffnung").await;
    let before = s.dump().await;
    let second = s.pause("Mittagessen").await;
    let changed = s.ok("move_timeplan_entry", move_entry(second, None)).await;
    assert_eq!(changed["changed"], false);
    s.ok("undo_timeplan_change", json!(null)).await;
    assert_eq!(s.dump().await, before);
    assert_eq!(s.starts().await, [(first, None)]);
}

#[tokio::test]
async fn saving_something_unchanged_keeps_the_last_change() {
    let s = setup().await;
    let block = s.block("EWU13", Some(DAY1)).await;
    let before = s.dump().await;
    s.pause("Mittagessen").await;
    let category_id = s.app.category_id("EWU13").await;
    for (command, body) in [
        (
            "edit_timeplan_entry",
            json!({ "id": block, "category_id": category_id, "earliest_start_time": DAY1 }),
        ),
        (
            "set_block_warmup",
            json!({ "timeplan_id": block, "einfahrzeit_seconds": null }),
        ),
    ] {
        assert_eq!(s.ok(command, body).await["changed"], false, "{command}");
    }
    s.ok("undo_timeplan_change", json!(null)).await;
    assert_eq!(s.dump().await, before);
}

#[tokio::test]
async fn a_refused_move_changes_nothing() {
    let s = setup().await;
    let first = s.pause("Eröffnung").await;
    let second = s.pause("Mittagessen").await;
    s.ok("timeplan_forward", json!(null)).await;
    s.refused(
        "move_timeplan_entry",
        move_entry(second, Some(first)),
        "Begonnenes bleibt",
    )
    .await;
    s.refused(
        "move_timeplan_entry",
        move_entry(second, Some(999)),
        "Der Eintrag ist nicht mehr da.",
    )
    .await;
}

#[tokio::test]
async fn deleting_a_days_first_entry_hands_its_start_on() {
    let s = setup().await;
    let first = s.block("EWU13", Some(DAY1)).await;
    let lunch = s.pause("Mittagessen").await;
    s.ok("delete_timeplan_entry", json!({ "id": first })).await;
    assert_eq!(s.starts().await, [(lunch, Some(DAY1.to_string()))]);
}

#[tokio::test]
async fn the_snapshot_holds_every_column() {
    let s = setup().await;
    let block = s.block("EWU13", Some(DAY1)).await;
    s.ok(
        "set_block_order",
        json!({ "timeplan_id": block, "slots": [{ "Break": { "label": "Pause", "duration_seconds": 60 } }] }),
    )
    .await;
    let mut conn = s.app.db.acquire().await.unwrap();
    let snapshot = einrad_server::timeplan::undo::snapshot(&mut conn)
        .await
        .unwrap();
    drop(conn);
    let snapshot: Value = serde_json::from_str(&snapshot).unwrap();
    for table in ["timeplan", "timeplan_slots"] {
        let mut columns = s.columns(table).await;
        columns.sort();
        let mut keys: Vec<_> = snapshot[table][0]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        keys.sort();
        assert_eq!(keys, columns, "{table}");
    }
}

#[tokio::test]
async fn every_recording_command_can_be_taken_back() {
    let s = setup().await;
    let anna = s.act("Anna").await;
    let berta = s.act("Berta").await;
    let first = s.block("EWU13", Some(DAY1)).await;
    let lunch = s.pause("Mittagessen").await;
    let late = s
        .add(json!({ "label": "Nachstarter", "kind": "acts" }))
        .await;
    let pause = |label: &str| json!({ "Break": { "label": label, "duration_seconds": 60 } });
    let act = |id: ActId| json!({ "Act": { "act_id": id } });
    s.ok(
        "set_block_order",
        json!({ "timeplan_id": late, "slots": [pause("Einfahren"), act(anna)] }),
    )
    .await;

    s.undone(
        "add_timeplan_entry",
        json!({ "label": "Eröffnung", "duration_seconds": 60, "after_id": first }),
    )
    .await;
    s.undone("move_timeplan_entry", move_entry(lunch, Some(first)))
        .await;
    s.undone(
        "set_block_warmup",
        json!({ "timeplan_id": first, "einfahrzeit_seconds": 90 }),
    )
    .await;
    // Takes an act from another block and adds a break.
    s.undone(
        "set_block_order",
        json!({ "timeplan_id": first, "slots": [act(anna), pause("Eis"), act(berta)] }),
    )
    .await;
    // Drops the break and sends the act home.
    s.undone(
        "set_block_order",
        json!({ "timeplan_id": late, "slots": [] }),
    )
    .await;
    s.undone(
        "edit_timeplan_entry",
        json!({ "id": late, "label": "Umbau", "duration_seconds": 60 }),
    )
    .await;
    // With a break, a foreign act and a day's start to hand on.
    s.undone("delete_timeplan_entry", json!({ "id": late }))
        .await;
    s.undone("delete_timeplan_entry", json!({ "id": first }))
        .await;
}

#[tokio::test]
async fn a_running_blocks_progress_and_reruns_survive_an_undo() {
    let s = setup().await;
    let anna = s.act("Anna").await;
    let berta = s.act("Berta").await;
    let block = s.block("EWU13", Some(DAY1)).await;
    let act = |id: ActId| json!({ "Act": { "act_id": id } });
    let pause = json!({ "Break": { "label": "Eis", "duration_seconds": 60 } });
    s.ok(
        "set_block_order",
        json!({ "timeplan_id": block, "slots": [pause, act(anna), act(berta)] }),
    )
    .await;
    // Warm-up, break, Anna.
    for _ in 0..3 {
        s.ok("timeplan_forward", json!(null)).await;
    }
    s.ok(
        "schedule_rerun",
        json!({ "timeplan_id": block, "start": { "Act": { "act_id": anna } } }),
    )
    .await;
    let (pause, rerun): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT id FROM timeplan_slots WHERE label IS NOT NULL),
            (SELECT id FROM timeplan_slots WHERE rerun)",
    )
    .fetch_one(&s.app.db)
    .await
    .unwrap();
    s.undone(
        "set_block_order",
        json!({ "timeplan_id": block, "slots": [
            { "Break": { "id": pause, "label": "Eis", "duration_seconds": 60 } },
            act(anna),
            { "Rerun": { "id": rerun } },
            act(berta),
        ] }),
    )
    .await;
}

#[tokio::test]
async fn undo_works_once() {
    let s = setup().await;
    s.pause("Eröffnung").await;
    s.ok("undo_timeplan_change", json!(null)).await;
    s.refused("undo_timeplan_change", json!(null), "keine Änderung")
        .await;
}

#[tokio::test]
async fn undo_is_only_for_who_made_the_change() {
    let s = setup().await;
    s.pause("Eröffnung").await;
    let other = s.app.create_organizer().await;
    let response = s
        .app
        .post(
            "/api/command/undo_timeplan_change",
            json!(null),
            Some(&other),
        )
        .await;
    assert_eq!(response.status, StatusCode::CONFLICT, "{:?}", response.body);

    // After their change, the first one can't undo anymore.
    let response = s
        .app
        .post(
            "/api/command/add_timeplan_entry",
            json!({ "label": "Pause", "duration_seconds": 60 }),
            Some(&other),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    s.refused("undo_timeplan_change", json!(null), "jemand anderes")
        .await;
}

#[tokio::test]
async fn undo_is_refused_after_a_change_that_is_not_recorded() {
    let s = setup().await;
    s.pause("Eröffnung").await;
    let lunch = s.pause("Mittagessen").await;
    s.ok("move_timeplan_up", json!({ "id": lunch })).await;
    s.refused("undo_timeplan_change", json!(null), "seitdem geändert")
        .await;
}

#[tokio::test]
async fn undo_is_refused_after_an_act_has_started() {
    let s = setup().await;
    let anna = s.act("Anna").await;
    s.block("EWU13", Some(DAY1)).await;
    // Only the act starts: the two tables stay as they are.
    sqlx::query("UPDATE acts SET started_at = datetime('now') WHERE id = ?")
        .bind(anna)
        .execute(&s.app.db)
        .await
        .unwrap();
    s.refused("undo_timeplan_change", json!(null), "seitdem geändert")
        .await;
}

#[tokio::test]
async fn undo_is_refused_when_something_of_before_is_gone() {
    let s = setup().await;
    let block = s.block("EWU13", Some(DAY1)).await;
    s.ok("delete_timeplan_entry", json!({ "id": block })).await;
    let category_id = s.app.category_id("EWU13").await;
    s.ok("delete_category", json!({ "category_id": category_id }))
        .await;
    s.refused("undo_timeplan_change", json!(null), "inzwischen gelöscht")
        .await;
}
