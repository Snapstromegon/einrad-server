//! Integration tests for the event-wide start numbers (#470, ADR 0040).

mod common;

use axum::http::StatusCode;
use common::{TestApp, rider_body};
use einrad_server::{
    config::CompetitionFile,
    ids::{ActId, ClubId, RiderId},
    seed,
};
use serde_json::{Value, json};

const START: &str = "2026-04-19T09:00:00Z";
/// The last migration before the start numbers.
const BEFORE: i64 = 20261222120000;

/// An app with a published start list and an empty timeplan.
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
    async fn command(&self, command: &str, body: Value) {
        self.app.start_command(&self.admin, command, body).await;
    }

    async fn seal(&self, sealed: bool) {
        self.command("set_start_numbers_sealed", json!({ "sealed": sealed }))
            .await;
    }

    /// A single female rider and their act: born 2015 is EWU13, 2018 EWU11.
    async fn act(&self, firstname: &str, born: i32) -> (RiderId, ActId) {
        let mut body = rider_body(self.club_id, firstname, true, false);
        body["birthdate"] = json!(format!("{born}-05-01T00:00:00.000Z"));
        let rider = self.app.add_rider(&self.owner, body).await;
        (rider, self.app.act_of(rider).await)
    }

    async fn entry(&self, home: &str, id: Value) {
        let mut body = json!({
            "earliest_start_time": START,
            "duration_seconds": null,
            "label": null,
        });
        body[home] = id;
        self.command("add_timeplan_entry", body).await;
    }

    async fn block(&self, category: &str) {
        let id = self.app.category_id(category).await;
        self.entry("category_id", json!(id)).await;
    }

    /// The block of "Finale EW": 2 places of "JE EW", 1 of "E EW".
    async fn final_block(&self) {
        let id = self.app.final_id("Finale EW").await;
        self.entry("final_id", json!(id)).await;
    }

    /// Orders the acts of the first block.
    async fn order(&self, acts: &[ActId]) {
        let block = self.get("/api/query/list_timeplan").await[0]["id"].clone();
        let slots: Vec<Value> = acts
            .iter()
            .map(|act| json!({ "Act": { "act_id": act } }))
            .collect();
        self.command(
            "set_block_order",
            json!({ "timeplan_id": block, "slots": slots }),
        )
        .await;
    }

    /// Replaces the slots of "Finale EW" with `(heat, count)` groups.
    async fn edit_final(&self, groups: &[(&str, i64)]) {
        let mut slot_groups = vec![];
        for (heat, count) in groups {
            slot_groups.push(json!({ "heat_id": self.app.heat_id(heat).await, "count": count }));
        }
        self.command(
            "edit_final",
            json!({
                "id": self.app.final_id("Finale EW").await,
                "new_name": "Finale EW",
                "description": "Finale Einzel Weiblich",
                "act_type": "single",
                "is_single_male": false,
                "einfahrzeit_seconds": 300,
                "act_duration_seconds": 180,
                "judge_duration_seconds": 120,
                "slot_groups": slot_groups,
            }),
        )
        .await;
    }

    async fn get(&self, uri: &str) -> Value {
        let response = self.app.get(uri, Some(&self.admin)).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        response.body
    }

    /// The `(firstname or finalist label, start_number)` of the predicted
    /// timeplan's starts, in order.
    async fn predicted(&self) -> Vec<(String, Option<i64>)> {
        let startlist = self.get("/api/query/startlist").await;
        let startlist = startlist.as_array().unwrap();
        self.get("/api/query/predict_timeplan").await["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["timeplan_entry"]["Acts"]["slots"].as_array())
            .flatten()
            .filter_map(|slot| {
                let (name, start) = if let Some(act) = slot.get("Act") {
                    let listed = startlist.iter().find(|a| a["id"] == act["id"]).unwrap();
                    (&listed["participants"][0]["firstname"], act)
                } else {
                    let finalist = slot.get("Finalist")?;
                    (&finalist["label"], finalist)
                };
                Some((
                    name.as_str().unwrap().to_string(),
                    start["start_number"].as_i64(),
                ))
            })
            .collect()
    }

    /// The `(firstname, start_number)` of the start list.
    async fn listed(&self) -> Vec<(String, Option<i64>)> {
        self.get("/api/query/startlist")
            .await
            .as_array()
            .unwrap()
            .iter()
            .map(|act| {
                let firstname = act["participants"][0]["firstname"].as_str().unwrap();
                (firstname.to_string(), act["start_number"].as_i64())
            })
            .collect()
    }
}

fn numbers(starts: &[(&str, i64)]) -> Vec<(String, Option<i64>)> {
    starts
        .iter()
        .map(|(name, number)| ((*name).to_string(), Some(*number)))
        .collect()
}

const FIRST: &str = "1. Finalist (JE EW)";
const SECOND: &str = "2. Finalist (JE EW)";
const THIRD: &str = "3. Finalist (JE EW)";
const OTHER: &str = "1. Finalist (E EW)";

#[tokio::test]
async fn numbers_follow_the_plan_until_sealed() {
    let s = setup().await;
    let (_, anna) = s.act("Anna", 2015).await;
    let (_, berta) = s.act("Berta", 2015).await;
    s.block("EWU13").await;
    s.final_block().await;

    assert_eq!(
        s.predicted().await,
        numbers(&[
            ("Anna", 1),
            ("Berta", 2),
            (FIRST, 3),
            (SECOND, 4),
            (OTHER, 5)
        ])
    );
    s.order(&[berta, anna]).await;
    assert_eq!(
        s.predicted().await[..2],
        numbers(&[("Berta", 1), ("Anna", 2)])
    );
    assert_eq!(s.listed().await, numbers(&[("Anna", 2), ("Berta", 1)]));
}

#[tokio::test]
async fn a_placed_act_has_another_number_in_the_final() {
    let s = setup().await;
    let (_, anna) = s.act("Anna", 2015).await;
    s.block("EWU13").await;
    s.final_block().await;
    let finals = s.get("/api/query/list_finals").await;
    let final_id = finals[0]["id"].clone();
    s.command(
        "set_final_placement",
        json!({
            "id": final_id,
            "slots": [{ "slot_id": finals[0]["slots"][0]["id"], "act_id": anna }],
        }),
    )
    .await;
    s.command(
        "set_final_published",
        json!({ "id": final_id, "published": true }),
    )
    .await;

    let timeplan = s.get("/api/query/predict_timeplan").await;
    let finalist = &timeplan["items"][1]["timeplan_entry"]["Acts"]["slots"][0]["Finalist"];
    assert_eq!(finalist["act"]["id"], json!(anna));
    assert_eq!(finalist["start_number"], json!(2));
    assert_eq!(s.listed().await, numbers(&[("Anna", 1)]));
}

#[tokio::test]
async fn sealed_numbers_never_change_and_new_starts_get_the_next() {
    let s = setup().await;
    let (_, anna) = s.act("Anna", 2015).await;
    let (dora_rider, dora) = s.act("Dora", 2015).await;
    let (_, berta) = s.act("Berta", 2015).await;
    // Not planned: numbered after the planned starts when sealing.
    s.act("Carla", 2018).await;
    s.block("EWU13").await;
    s.final_block().await;
    s.seal(true).await;
    s.seal(true).await;

    let sealed = numbers(&[("Carla", 7), ("Anna", 1), ("Dora", 2), ("Berta", 3)]);
    assert_eq!(s.listed().await, sealed);

    s.order(&[berta, dora, anna]).await;
    s.app.close_registration().await;
    for withdrawn in [true, false] {
        s.command(
            "set_act_withdrawn",
            json!({ "act_id": dora, "withdrawn": withdrawn }),
        )
        .await;
    }
    // Run the first act, then take it back to run it again.
    s.command("timeplan_forward", json!(null)).await;
    s.command("timeplan_backward", json!(null)).await;
    assert_eq!(s.listed().await, sealed);

    // A deleted act leaves a gap, even as the highest number.
    common::set_registration_status(&s.app.db, &common::open_registration()).await;
    let (erna_rider, _) = s.act("Erna", 2015).await;
    assert_eq!(s.listed().await.last().unwrap().1, Some(8));
    for rider_id in [erna_rider, dora_rider] {
        s.command("delete_rider", json!({ "rider_id": rider_id }))
            .await;
    }
    s.act("Frida", 2015).await;
    assert_eq!(
        s.listed().await,
        numbers(&[("Carla", 7), ("Anna", 1), ("Berta", 3), ("Frida", 9)])
    );
    // The CSV has the same numbers, the finalist places' too.
    let csv = s.app.get_raw("/api/query/get_startlist_csv", &[]).await;
    let csv = String::from_utf8(csv.bytes).unwrap();
    for number in [1, 3, 9] {
        assert!(csv.contains(&format!(";1;{number};Deutschland;")), "{csv}");
    }
    assert!(csv.contains(&format!("{FIRST} (Startnummer 4)")), "{csv}");
}

#[tokio::test]
async fn editing_a_sealed_final_keeps_the_numbers_of_its_places() {
    let s = setup().await;
    s.final_block().await;
    s.seal(true).await;
    assert_eq!(
        s.predicted().await,
        numbers(&[(FIRST, 1), (SECOND, 2), (OTHER, 3)])
    );

    // Reordered and shrunk, then grown again: the slots are all new rows.
    s.edit_final(&[("E EW", 1), ("JE EW", 1)]).await;
    assert_eq!(s.predicted().await, numbers(&[(OTHER, 3), (FIRST, 1)]));
    s.edit_final(&[("JE EW", 3), ("E EW", 1)]).await;
    assert_eq!(
        s.predicted().await,
        numbers(&[(FIRST, 1), (SECOND, 2), (THIRD, 4), (OTHER, 3)])
    );
}

#[tokio::test]
async fn a_heat_in_two_groups_of_a_final_counts_on() {
    let s = setup().await;
    s.final_block().await;
    s.edit_final(&[("JE EW", 1), ("E EW", 1), ("JE EW", 1)])
        .await;
    s.seal(true).await;
    assert_eq!(
        s.predicted().await,
        numbers(&[(FIRST, 1), (OTHER, 2), (SECOND, 3)])
    );
}

#[tokio::test]
async fn a_skipped_vorlauf_numbers_the_act_in_the_final_only() {
    let s = setup().await;
    s.act("Anna", 2015).await;
    sqlx::query("UPDATE heats SET skip = TRUE WHERE name = 'JE EW'")
        .execute(&s.app.db)
        .await
        .unwrap();
    s.block("EWU13").await;
    s.final_block().await;
    // The unused places of "JE EW" aren't planned.
    assert_eq!(s.predicted().await, numbers(&[(OTHER, 1), ("Anna", 2)]));
    assert_eq!(s.listed().await, numbers(&[("Anna", 2)]));

    s.seal(true).await;
    // Un-skipped, the Vorlauf is the act's own run; the places have theirs.
    sqlx::query("UPDATE heats SET skip = FALSE")
        .execute(&s.app.db)
        .await
        .unwrap();
    assert_eq!(
        s.predicted().await,
        numbers(&[("Anna", 2), (FIRST, 3), (SECOND, 4), (OTHER, 1)])
    );
}

#[tokio::test]
async fn taking_the_seal_back_counts_from_1_again() {
    let s = setup().await;
    let (anna_rider, _) = s.act("Anna", 2015).await;
    let (_, berta) = s.act("Berta", 2015).await;
    let (_, carla) = s.act("Carla", 2015).await;
    s.block("EWU13").await;
    s.seal(true).await;
    s.command("delete_rider", json!({ "rider_id": anna_rider }))
        .await;
    s.order(&[carla, berta]).await;
    assert_eq!(s.listed().await, numbers(&[("Berta", 2), ("Carla", 3)]));

    s.seal(false).await;
    let plan = numbers(&[("Berta", 2), ("Carla", 1)]);
    assert_eq!(s.listed().await, plan);
    s.seal(true).await;
    assert_eq!(s.listed().await, plan);
}

#[tokio::test]
async fn deleting_a_final_and_its_heat_keeps_their_numbers_taken() {
    let s = setup().await;
    s.final_block().await;
    s.seal(true).await;
    let final_id = s.app.final_id("Finale EW").await;
    let heat_id = s.app.heat_id("E EW").await;
    s.command("delete_final", json!({ "id": final_id })).await;
    s.command("delete_heat", json!({ "id": heat_id })).await;

    s.act("Anna", 2015).await;
    assert_eq!(s.listed().await, numbers(&[("Anna", 4)]));
}

#[tokio::test]
async fn replacing_the_competition_keeps_the_acts_numbers_only() {
    let s = setup().await;
    s.act("Anna", 2015).await;
    s.block("EWU13").await;
    s.final_block().await;
    s.seal(true).await;

    let file = include_str!("fixtures/competition.toml").replacen(
        "fee_per_start = 15",
        "fee_per_start = 20",
        1,
    );
    let file = CompetitionFile::parse(&file).unwrap();
    seed::apply(&s.app.db, Some(&file), true).await.unwrap();
    sqlx::query("DELETE FROM timeplan")
        .execute(&s.app.db)
        .await
        .unwrap();
    s.block("EWU13").await;
    s.final_block().await;

    // The heats are new ones, so their places are too.
    assert_eq!(
        s.predicted().await,
        numbers(&[("Anna", 1), (FIRST, 5), (SECOND, 6), (OTHER, 7)])
    );
}

#[tokio::test]
async fn only_those_who_plan_the_competition_can_seal() {
    let s = setup().await;
    let lead = s.app.create_user_with_roles("Lead", &["jury_lead"]).await;
    let lead = s.app.cookie_for(lead);
    for (cookie, status) in [
        (None, StatusCode::UNAUTHORIZED),
        (Some(s.owner.as_str()), StatusCode::FORBIDDEN),
        (Some(lead.as_str()), StatusCode::FORBIDDEN),
        (Some(s.admin.as_str()), StatusCode::OK),
    ] {
        let response = s
            .app
            .post(
                "/api/command/set_start_numbers_sealed",
                json!({ "sealed": true }),
                cookie,
            )
            .await;
        assert_eq!(response.status, status);
    }
    let status = s.get("/api/query/get_system_status").await;
    assert_eq!(status["start_numbers_sealed"], json!(true));
}

#[tokio::test]
async fn unsealed_numbers_are_as_hidden_as_the_start_list() {
    let s = setup().await;
    common::set_startlist_published(&s.app.db, false).await;
    for uri in [
        "/api/query/startlist",
        "/api/query/predict_timeplan",
        "/api/query/get_startlist_csv",
    ] {
        let response = s.app.get(uri, Some(&s.owner)).await;
        assert_eq!(response.status, StatusCode::FORBIDDEN, "{uri}");
    }
}

#[tokio::test]
async fn migrating_counts_the_places_of_a_heat_through_a_final() {
    let s = setup().await;
    let migrator = sqlx::migrate!("./migrations");
    migrator.undo(&s.app.db, BEFORE).await.unwrap();
    // As a heat in two groups was numbered before.
    sqlx::query("UPDATE final_slots SET number = 1")
        .execute(&s.app.db)
        .await
        .unwrap();
    migrator.run(&s.app.db).await.unwrap();
    let places: Vec<i64> = sqlx::query_scalar("SELECT number FROM final_slots ORDER BY position")
        .fetch_all(&s.app.db)
        .await
        .unwrap();
    assert_eq!(places, [1, 2, 1]);
}
