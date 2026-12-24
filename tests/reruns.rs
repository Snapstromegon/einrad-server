//! Integration tests for reruns (Wiederholung, ADR 0037): a second slot in
//! the timeplan for a start that has begun.

mod common;

use axum::http::StatusCode;
use common::{TestApp, TestResponse};
use einrad_server::ids::{ActId, ClubId};
use serde_json::{Value, json};

/// Format sent by the admin frontend.
const START: &str = "2026-04-19T09:00:00Z";

/// The last migration before the reruns.
const BEFORE: i64 = 20_261_223_170_000;

struct Setup {
    app: TestApp,
    admin: String,
    owner: String,
    club_id: ClubId,
}

async fn setup() -> Setup {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    let (owner, club_id) = app.create_club_owner("Owner", "RSV").await;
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

    async fn ok(&self, command: &str, body: Value) {
        let response = self.post(command, body).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    }

    async fn rejected(&self, command: &str, body: Value, message: &str) {
        let response = self.post(command, body).await;
        assert_ne!(response.status, StatusCode::OK, "{command}");
        assert!(
            response.body.to_string().contains(message),
            "expected „{message}“ in {:?}",
            response.body
        );
    }

    async fn forward(&self) {
        self.ok("timeplan_forward", json!(null)).await;
    }

    async fn backward(&self) {
        self.ok("timeplan_backward", json!(null)).await;
    }

    /// An EWU13 single act (born 2015).
    async fn act(&self, firstname: &str) -> ActId {
        self.app
            .add_single_act(&self.owner, self.club_id, firstname)
            .await
    }

    async fn entry(&self, home: &str, id: Value) -> i64 {
        let mut body = json!({
            "earliest_start_time": START,
            "duration_seconds": null,
            "label": null,
        });
        body[home] = id;
        self.ok("add_timeplan_entry", body).await;
        sqlx::query_scalar("SELECT MAX(id) FROM timeplan")
            .fetch_one(&self.app.db)
            .await
            .unwrap()
    }

    async fn block(&self, category: &str) -> i64 {
        let id = self.app.category_id(category).await;
        self.entry("category_id", json!(id)).await
    }

    async fn label_block(&self, label: &str) -> i64 {
        self.ok(
            "add_timeplan_entry",
            json!({
                "earliest_start_time": null,
                "duration_seconds": null,
                "label": label,
                "kind": "acts",
            }),
        )
        .await;
        sqlx::query_scalar("SELECT MAX(id) FROM timeplan")
            .fetch_one(&self.app.db)
            .await
            .unwrap()
    }

    async fn get(&self, uri: &str) -> Value {
        let response = self.app.get(uri, Some(&self.admin)).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        response.body
    }

    /// The slots of the start block `id`, without the variant wrapper.
    async fn slots(&self, id: i64) -> Vec<Value> {
        let timeplan = self.get("/api/query/predict_timeplan").await;
        let item = timeplan["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == id)
            .unwrap()
            .clone();
        item["timeplan_entry"]["Acts"]["slots"]
            .as_array()
            .unwrap()
            .iter()
            .map(|slot| {
                slot.get("Act")
                    .or(slot.get("Finalist"))
                    .or(slot.get("Break"))
                    .unwrap()
                    .clone()
            })
            .collect()
    }

    /// `(act id, is a rerun, status)` of the block's act slots.
    async fn runs(&self, id: i64) -> Vec<(String, bool, String)> {
        self.slots(id)
            .await
            .iter()
            .map(|slot| {
                (
                    slot["id"].as_str().unwrap().to_string(),
                    !slot["rerun"].is_null(),
                    slot["status"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    }

    /// The slot id of the block's only rerun.
    async fn rerun_id(&self, block: i64) -> i64 {
        self.slots(block)
            .await
            .iter()
            .find_map(|slot| slot["rerun"].as_i64())
            .unwrap()
    }

    async fn schedule(&self, block: i64, act: ActId) {
        self.ok("schedule_rerun", rerun(block, act)).await;
    }
}

fn rerun(block: i64, act: ActId) -> Value {
    json!({ "timeplan_id": block, "start": { "Act": { "act_id": act } } })
}

fn run(act: ActId, rerun: bool, status: &str) -> (String, bool, String) {
    (act.to_string(), rerun, status.to_string())
}

#[tokio::test]
async fn a_rerun_runs_at_the_end_of_its_block_and_leaves_the_first_run() {
    let s = setup().await;
    let anna = s.act("Anna").await;
    let berta = s.act("Berta").await;
    let block = s.block("EWU13").await;
    // Warm-up, Anna.
    s.forward().await;
    s.forward().await;
    s.ok("set_act_music_started", json!({ "act_id": anna }))
        .await;
    // Anna is judged, Berta starts.
    s.forward().await;
    let first = s.slots(block).await[0].clone();

    s.schedule(block, anna).await;
    assert_eq!(
        s.runs(block).await,
        [
            run(anna, false, "Ended"),
            run(berta, false, "Planned"),
            run(anna, true, "Planned"),
        ]
    );
    // A rerun alone is no stored order.
    let listed = s.get("/api/query/list_timeplan").await;
    assert_eq!(listed[0]["manually_ordered"], false);
    // The first run is as before; the rerun keeps its number and durations.
    let slots = s.slots(block).await;
    assert_eq!(slots[0]["music_started_at"], first["music_started_at"]);
    for key in [
        "start_number",
        "act_duration_seconds",
        "judge_duration_seconds",
    ] {
        assert_eq!(slots[2][key], slots[0][key], "{key}");
    }
    // Berta keeps the number after Anna's, the rerun takes none.
    assert_eq!(slots[1]["start_number"], 2);
    assert_eq!(slots[2]["start_number"], 1);

    // Berta, then the rerun; its music and times are its own.
    s.forward().await;
    s.forward().await;
    s.forward().await;
    s.ok("set_act_music_started", json!({ "act_id": anna }))
        .await;
    let slots = s.slots(block).await;
    assert_eq!(slots[2]["status"], "Started");
    assert!(slots[2]["music_started_at"].is_string());
    assert_eq!(slots[0]["music_started_at"], first["music_started_at"]);
    assert_eq!(slots[0]["started_at"], first["started_at"]);

    // Ending it ends the block.
    s.forward().await;
    let timeplan = s.get("/api/query/predict_timeplan").await;
    assert_eq!(timeplan["items"][0]["status"], "Ended");
    assert_eq!(
        s.runs(block).await,
        [
            run(anna, false, "Ended"),
            run(berta, false, "Ended"),
            run(anna, true, "Ended"),
        ]
    );
    // Back: the rerun runs again, then it is planned again without music.
    s.backward().await;
    assert_eq!(s.runs(block).await[2], run(anna, true, "Started"));
    s.backward().await;
    assert_eq!(s.runs(block).await[2], run(anna, true, "Planned"));
    assert!(s.slots(block).await[2]["music_started_at"].is_null());
    assert!(s.slots(block).await[0]["ended_at"].is_string());
}

#[tokio::test]
async fn a_start_that_is_running_can_be_rerun_right_after_itself() {
    let s = setup().await;
    let anna = s.act("Anna").await;
    let block = s.block("EWU13").await;
    s.forward().await;
    s.forward().await;
    s.schedule(block, anna).await;
    // Anna ends and is judged; the next step starts her rerun.
    s.forward().await;
    s.forward().await;
    assert_eq!(
        s.runs(block).await,
        [run(anna, false, "Ended"), run(anna, true, "Started")]
    );
}

#[tokio::test]
async fn zurueck_past_the_first_run_keeps_the_planned_rerun() {
    let s = setup().await;
    let anna = s.act("Anna").await;
    let block = s.block("EWU13").await;
    s.forward().await;
    s.forward().await;
    s.schedule(block, anna).await;
    s.backward().await;
    assert_eq!(
        s.runs(block).await,
        [run(anna, false, "Planned"), run(anna, true, "Planned")]
    );
}

#[tokio::test]
async fn only_a_begun_start_gets_one_planned_rerun_in_an_open_block() {
    let s = setup().await;
    let anna = s.act("Anna").await;
    let berta = s.act("Berta").await;
    let block = s.block("EWU13").await;
    let later = s.label_block("Nachstarter").await;
    let custom = {
        s.ok(
            "add_timeplan_entry",
            json!({ "earliest_start_time": null, "label": "Siegerehrung", "duration_seconds": 60 }),
        )
        .await;
        sqlx::query_scalar::<_, i64>("SELECT MAX(id) FROM timeplan")
            .fetch_one(&s.app.db)
            .await
            .unwrap()
    };

    s.rejected("schedule_rerun", rerun(later, anna), "schon begonnen")
        .await;
    s.forward().await;
    s.forward().await;
    s.rejected("schedule_rerun", rerun(later, berta), "schon begonnen")
        .await;
    s.rejected("schedule_rerun", rerun(custom, anna), "Startblock")
        .await;
    let response = s.post("schedule_rerun", rerun(9999, anna)).await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    let response = s
        .app
        .post(
            "/api/command/schedule_rerun",
            rerun(later, anna),
            Some(&s.owner),
        )
        .await;
    assert_eq!(response.status, StatusCode::FORBIDDEN);

    s.schedule(later, anna).await;
    s.rejected(
        "schedule_rerun",
        rerun(block, anna),
        "schon eine Wiederholung",
    )
    .await;
    let id = s.rerun_id(later).await;
    let response = s
        .app
        .post(
            "/api/command/remove_rerun",
            json!({ "id": id }),
            Some(&s.owner),
        )
        .await;
    assert_eq!(response.status, StatusCode::FORBIDDEN);
    s.ok("remove_rerun", json!({ "id": id })).await;
    assert!(s.slots(later).await.is_empty());
    let response = s.post("remove_rerun", json!({ "id": id })).await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);

    // Run the whole block: it takes no rerun any more.
    s.forward().await;
    s.forward().await;
    s.forward().await;
    s.rejected("schedule_rerun", rerun(block, anna), "schon beendet")
        .await;
    // A rerun that ran stays, and its start can be rerun again.
    s.schedule(later, anna).await;
    s.forward().await;
    let id = s.rerun_id(later).await;
    s.forward().await;
    s.rejected("remove_rerun", json!({ "id": id }), "schon begonnen")
        .await;
}

#[tokio::test]
async fn a_planned_rerun_moves_like_a_start_and_is_never_dropped_silently() {
    let s = setup().await;
    let anna = s.act("Anna").await;
    let berta = s.act("Berta").await;
    let block = s.block("EWU13").await;
    let later = s.label_block("Nachstarter").await;
    s.forward().await;
    s.forward().await;
    s.schedule(block, anna).await;
    let id = s.rerun_id(block).await;
    let move_rerun = json!({ "Rerun": { "id": id } });

    // Before Berta: the stored order.
    let anna_slot = json!({ "Act": { "act_id": anna } });
    let berta_slot = json!({ "Act": { "act_id": berta } });
    s.ok(
        "set_block_order",
        json!({ "timeplan_id": block, "slots": [anna_slot, move_rerun, berta_slot] }),
    )
    .await;
    assert_eq!(
        s.runs(block).await,
        [
            run(anna, false, "Started"),
            run(anna, true, "Planned"),
            run(berta, false, "Planned"),
        ]
    );
    s.rejected(
        "set_block_order",
        json!({ "timeplan_id": block, "slots": [anna_slot, berta_slot] }),
        "Wiederholung fehlt",
    )
    .await;

    // Into another block, which then can't be deleted with it.
    s.ok(
        "set_block_order",
        json!({ "timeplan_id": later, "slots": [move_rerun] }),
    )
    .await;
    assert_eq!(s.runs(later).await, [run(anna, true, "Planned")]);
    assert_eq!(s.runs(block).await.len(), 2);
    s.rejected(
        "delete_timeplan_entry",
        json!({ "id": later }),
        "Wiederholung eingeplant",
    )
    .await;
    // Resetting the order keeps it.
    s.ok("reset_block_order", json!({ "timeplan_id": later }))
        .await;
    assert_eq!(s.runs(later).await, [run(anna, true, "Planned")]);
    // Combining the blocks takes it along, alternating like any start.
    let third = s.label_block("Zugabe").await;
    s.ok(
        "set_block_order",
        json!({ "timeplan_id": third, "slots": [move_rerun] }),
    )
    .await;
    s.ok(
        "combine_blocks",
        json!({ "first_id": block, "second_id": third }),
    )
    .await;
    assert_eq!(
        s.runs(block).await,
        [
            run(anna, false, "Started"),
            run(berta, false, "Planned"),
            run(anna, true, "Planned"),
        ]
    );
}

#[tokio::test]
async fn startlist_and_csv_list_the_act_once_and_label_the_rerun() {
    let s = setup().await;
    let anna = s.act("Anna").await;
    let block = s.block("EWU13").await;
    s.forward().await;
    s.forward().await;
    s.schedule(block, anna).await;

    let listed = s.get("/api/query/startlist").await;
    assert_eq!(listed.as_array().unwrap().len(), 1);
    let csv = s.get("/api/query/get_startlist_csv").await;
    let csv = csv.as_str().unwrap();
    let rows: Vec<&str> = csv.lines().filter(|l| l.starts_with("Einzel")).collect();
    assert_eq!(rows.len(), 1, "{csv}");
    let reruns: Vec<&str> = csv.lines().filter(|l| l.contains("Wiederholung")).collect();
    assert_eq!(reruns.len(), 1, "{csv}");
    assert!(reruns[0].starts_with("# "), "{csv}");
    assert!(reruns[0].contains("Anna"), "{csv}");
    assert!(reruns[0].ends_with("(Startnummer 1)"), "{csv}");
}

#[tokio::test]
async fn a_rerun_takes_no_start_number_when_sealing() {
    let s = setup().await;
    let anna = s.act("Anna").await;
    let block = s.block("EWU13").await;
    s.forward().await;
    s.forward().await;
    s.schedule(block, anna).await;
    s.ok("set_start_numbers_sealed", json!({ "sealed": true }))
        .await;
    let numbers: Vec<i64> =
        sqlx::query_scalar("SELECT number FROM start_numbers WHERE act_id IS NOT NULL")
            .fetch_all(&s.app.db)
            .await
            .unwrap();
    assert_eq!(numbers, [1]);
    // Anna's and the three places of the seeded finals, which aren't planned.
    let all: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM start_numbers")
        .fetch_one(&s.app.db)
        .await
        .unwrap();
    assert_eq!(all, 4);
    assert_eq!(s.slots(block).await[1]["start_number"], 1);
}

#[tokio::test]
async fn a_withdrawn_acts_rerun_is_left_out() {
    let s = setup().await;
    let anna = s.act("Anna").await;
    s.act("Berta").await;
    let block = s.block("EWU13").await;
    s.forward().await;
    s.forward().await;
    s.schedule(block, anna).await;
    s.ok(
        "set_act_withdrawn",
        json!({ "act_id": anna, "withdrawn": true }),
    )
    .await;
    assert!(
        s.runs(block)
            .await
            .iter()
            .all(|(id, _, _)| *id != anna.to_string())
    );
    s.ok(
        "set_act_withdrawn",
        json!({ "act_id": anna, "withdrawn": false }),
    )
    .await;
    assert_eq!(
        s.runs(block).await.last().unwrap(),
        &run(anna, true, "Planned")
    );
    // Deleting the act (every delete path is this statement) takes both runs.
    sqlx::query("DELETE FROM acts WHERE id = ?")
        .bind(anna)
        .execute(&s.app.db)
        .await
        .unwrap();
    assert_eq!(s.runs(block).await.len(), 1);
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM timeplan_slots WHERE rerun")
        .fetch_one(&s.app.db)
        .await
        .unwrap();
    assert_eq!(rows, 0);
}

#[tokio::test]
async fn a_finalist_slot_is_rerun_with_the_finals_durations_and_its_own_times() {
    let s = setup().await;
    let anna = s.act("Anna").await;
    let final_id = s.app.final_id("Finale EW").await;
    let block = s.entry("final_id", json!(final_id)).await;
    let finals = s.get("/api/query/list_finals").await;
    let slot = finals
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == json!(final_id))
        .unwrap()["slots"][0]
        .clone();
    s.ok(
        "set_final_placement",
        json!({ "id": final_id, "slots": [{ "slot_id": slot["id"], "act_id": anna }] }),
    )
    .await;
    s.ok(
        "set_final_published",
        json!({ "id": final_id, "published": true }),
    )
    .await;
    // Warm-up, the first finalist.
    s.forward().await;
    s.forward().await;
    let first = s.slots(block).await[0].clone();
    let body = json!({ "timeplan_id": block, "start": {
        "Finalist": { "heat_id": first["heat_id"], "number": first["number"] } } });
    s.ok("schedule_rerun", body.clone()).await;
    s.rejected("schedule_rerun", body, "schon eine Wiederholung")
        .await;
    let slots = s.slots(block).await;
    let rerun = slots.last().unwrap();
    assert!(rerun["rerun"].is_i64());
    assert_eq!(rerun["status"], "Planned");
    assert_eq!(rerun["start_number"], first["start_number"]);
    assert_eq!(rerun["act_duration_seconds"], first["act_duration_seconds"]);
    assert_eq!(rerun["act"]["id"], json!(anna));

    // The other places, then the rerun with its own music start.
    let others = slots.len() - 2;
    for _ in 0..=others {
        s.forward().await;
        s.forward().await;
    }
    // Her video plays for the rerun too.
    sqlx::query("UPDATE acts SET act_format = 'video' WHERE id = ?")
        .bind(anna)
        .execute(&s.app.db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO video_applications
            (id, act_id, video_url, submitted_at, updated_at,
             download_state, video_file, video_size, video_content_type)
        VALUES (?, ?, 'https://example.org/v', '', '', 'ready', 'video', 0, 'video/mp4')",
    )
    .bind(uuid::Uuid::new_v4())
    .bind(anna)
    .execute(&s.app.db)
    .await
    .unwrap();
    s.ok(
        "set_video_playback",
        json!({ "act_id": anna, "playback": { "position": 0.0, "playing": true } }),
    )
    .await;
    let slots = s.slots(block).await;
    let rerun = slots.last().unwrap();
    assert_eq!(rerun["status"], "Started");
    assert!(rerun["music_started_at"].is_string());
    assert!(slots[0]["music_started_at"].is_null());
    let csv = s.get("/api/query/get_startlist_csv").await;
    assert!(csv.as_str().unwrap().contains("Wiederholung: 1. Finalist"));
}

#[tokio::test]
async fn the_migration_keeps_the_slots_both_ways() {
    let s = setup().await;
    let anna = s.act("Anna").await;
    let berta = s.act("Berta").await;
    let block = s.block("EWU13").await;
    s.ok(
        "set_block_order",
        json!({ "timeplan_id": block, "slots": [
            { "Act": { "act_id": berta } },
            { "Break": { "id": null, "label": "Pause", "duration_seconds": 60 } },
            { "Act": { "act_id": anna } },
        ] }),
    )
    .await;
    let rows = async || -> Vec<(i64, i64, Option<String>)> {
        sqlx::query_as("SELECT id, position, label FROM timeplan_slots ORDER BY id")
            .fetch_all(&s.app.db)
            .await
            .unwrap()
    };
    let before = rows().await;
    assert_eq!(before.len(), 3);

    let migrator = sqlx::migrate!("./migrations");
    migrator.undo(&s.app.db, BEFORE).await.unwrap();
    assert_eq!(rows().await, before);
    migrator.run(&s.app.db).await.unwrap();
    assert_eq!(rows().await, before);

    // Down drops the reruns, which the old table can't hold.
    s.forward().await;
    s.forward().await;
    s.schedule(block, berta).await;
    assert_eq!(rows().await.len(), 4);
    migrator.undo(&s.app.db, BEFORE).await.unwrap();
    assert_eq!(rows().await, before);
    migrator.run(&s.app.db).await.unwrap();

    // The constraints: a start waits for one rerun, and only reruns have
    // progress next to an act.
    s.schedule(block, berta).await;
    for sql in [
        "INSERT INTO timeplan_slots (timeplan_id, position, act_id, rerun) \
         SELECT timeplan_id, 9, act_id, TRUE FROM timeplan_slots WHERE rerun",
        "INSERT INTO timeplan_slots (timeplan_id, position, act_id) \
         SELECT timeplan_id, 9, act_id FROM timeplan_slots WHERE rerun",
        "UPDATE timeplan_slots SET started_at = '2026-04-19' WHERE act_id IS NOT NULL AND NOT rerun",
        "UPDATE timeplan_slots SET ended_at = '2026-04-19' WHERE rerun",
        "UPDATE timeplan_slots SET label = 'x' WHERE rerun",
    ] {
        assert!(sqlx::query(sql).execute(&s.app.db).await.is_err(), "{sql}");
    }
}
