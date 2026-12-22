//! Integration tests for the event-wide start numbers (#470, ADR 0040).

mod common;

use axum::http::StatusCode;
use common::{TestApp, rider_body};
use einrad_server::ids::{ActId, ClubId, RiderId};
use serde_json::{Value, json};

const START: &str = "2026-04-19T09:00:00Z";
/// The last migration before the start numbers.
const BEFORE: i64 = 20261222120000;

/// An app with an unpublished start list and an empty timeplan.
struct Setup {
    app: TestApp,
    admin: String,
    owner: String,
    club_id: ClubId,
}

async fn setup() -> Setup {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    common::set_startlist_published(&app.db, false).await;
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

    async fn publish(&self, published: bool) {
        self.command("set_startlist_published", json!({ "published": published }))
            .await;
    }

    /// A single female rider and their act: born 2015 is EWU13, 2018 EWU11.
    async fn act(&self, firstname: &str, born: i32) -> (RiderId, ActId) {
        let mut body = rider_body(self.club_id, firstname, true, false);
        body["birthdate"] = json!(format!("{born}-05-01T00:00:00.000Z"));
        let rider = self.app.add_rider(&self.owner, body).await;
        (rider, self.app.act_of(rider).await)
    }

    async fn block(&self, category: &str) {
        let category_id = self.app.category_id(category).await;
        self.command(
            "add_timeplan_entry",
            json!({
                "earliest_start_time": START,
                "duration_seconds": null,
                "label": null,
                "category_id": category_id,
            }),
        )
        .await;
    }

    async fn final_block(&self) {
        let final_id = self.app.final_id("Finale EW").await;
        self.command(
            "add_timeplan_entry",
            json!({
                "earliest_start_time": null,
                "duration_seconds": null,
                "label": null,
                "final_id": final_id,
            }),
        )
        .await;
    }

    async fn number(&self, act: ActId) -> Option<i64> {
        sqlx::query_scalar("SELECT number FROM start_numbers WHERE act_id = ?")
            .bind(act)
            .fetch_optional(&self.app.db)
            .await
            .unwrap()
    }

    async fn numbers(&self, acts: &[ActId]) -> Vec<Option<i64>> {
        let mut numbers = vec![];
        for act in acts {
            numbers.push(self.number(*act).await);
        }
        numbers
    }

    async fn get(&self, uri: &str) -> Value {
        let response = self.app.get(uri, Some(&self.admin)).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        response.body
    }

    /// The `(act id, start_number)` of the predicted timeplan's starts.
    async fn predicted(&self) -> Vec<(Value, Value)> {
        let timeplan = self.get("/api/query/predict_timeplan").await;
        timeplan["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["timeplan_entry"]["Acts"]["slots"].as_array())
            .flatten()
            .filter_map(|slot| {
                let act = if slot["Act"].is_object() {
                    &slot["Act"]
                } else {
                    &slot["Finalist"]["act"]
                };
                act.is_object()
                    .then(|| (act["id"].clone(), act["start_number"].clone()))
            })
            .collect()
    }
}

#[tokio::test]
async fn publishing_numbers_the_acts_in_planned_order() {
    let s = setup().await;
    let (_, anna) = s.act("Anna", 2018).await;
    let (_, berta) = s.act("Berta", 2015).await;
    // Planned the other way round than the categories are ordered.
    s.block("EWU13").await;
    s.block("EWU11").await;

    assert_eq!(s.numbers(&[berta, anna]).await, [None, None]);
    let startlist = s.get("/api/query/startlist").await;
    assert_eq!(startlist[0]["start_number"], Value::Null);

    s.publish(true).await;
    assert_eq!(s.numbers(&[berta, anna]).await, [Some(1), Some(2)]);
    let startlist = s.get("/api/query/startlist").await;
    let listed: Vec<_> = startlist
        .as_array()
        .unwrap()
        .iter()
        .map(|act| (act["id"].clone(), act["start_number"].clone()))
        .collect();
    assert_eq!(listed, [(json!(anna), json!(2)), (json!(berta), json!(1))]);
    assert_eq!(
        s.predicted().await,
        [(json!(berta), json!(1)), (json!(anna), json!(2))]
    );
}

#[tokio::test]
async fn reordering_and_repeating_change_no_number() {
    let s = setup().await;
    let (_, anna) = s.act("Anna", 2015).await;
    let (_, berta) = s.act("Berta", 2015).await;
    s.block("EWU13").await;
    s.publish(true).await;
    let before = s.numbers(&[anna, berta]).await;

    let block = s.get("/api/query/list_timeplan").await[0]["id"].clone();
    s.command(
        "set_block_order",
        json!({
            "timeplan_id": block,
            "slots": [{ "Act": { "act_id": berta } }, { "Act": { "act_id": anna } }],
        }),
    )
    .await;
    // Run the first act, then take it back to run it again.
    s.command("timeplan_forward", json!(null)).await;
    s.command("timeplan_backward", json!(null)).await;
    s.publish(true).await;

    assert_eq!(s.numbers(&[anna, berta]).await, before);
}

#[tokio::test]
async fn late_acts_get_the_next_number_and_dropped_ones_leave_a_gap() {
    let s = setup().await;
    let (_, anna) = s.act("Anna", 2015).await;
    s.block("EWU13").await;
    s.publish(true).await;

    let (dora_rider, dora) = s.act("Dora", 2015).await;
    assert_eq!(s.numbers(&[anna, dora]).await, [Some(1), Some(2)]);

    s.app.close_registration().await;
    s.command(
        "set_act_withdrawn",
        json!({ "act_id": dora, "withdrawn": true }),
    )
    .await;
    s.command(
        "set_act_withdrawn",
        json!({ "act_id": dora, "withdrawn": false }),
    )
    .await;
    assert_eq!(s.number(dora).await, Some(2));

    // Even the highest number isn't handed out again.
    s.command("delete_rider", json!({ "rider_id": dora_rider }))
        .await;
    common::set_registration_status(&s.app.db, &common::open_registration()).await;
    let (_, erna) = s.act("Erna", 2015).await;
    assert_eq!(s.number(erna).await, Some(3));

    // Unpublishing and publishing again reassigns nothing.
    s.publish(false).await;
    let (_, frida) = s.act("Frida", 2015).await;
    assert_eq!(s.number(frida).await, None);
    s.publish(true).await;
    assert_eq!(
        s.numbers(&[anna, erna, frida]).await,
        [Some(1), Some(3), Some(4)]
    );
    // The CSV has the start numbers, gaps included, not a count of its own.
    let csv = s.app.get_raw("/api/query/get_startlist_csv", &[]).await;
    let csv = String::from_utf8(csv.bytes).unwrap();
    for number in [1, 3, 4] {
        assert!(csv.contains(&format!(";1;{number};Deutschland;")), "{csv}");
    }
}

#[tokio::test]
async fn acts_outside_the_plan_are_numbered_last_and_keep_it() {
    let s = setup().await;
    let group = s.app.create_group(&s.owner, s.club_id, "Die Räder").await;
    let (_, anna) = s.act("Anna", 2015).await;
    let (_, berta) = s.act("Berta", 2015).await;
    s.app.close_registration().await;
    s.command(
        "set_act_withdrawn",
        json!({ "act_id": anna, "withdrawn": true }),
    )
    .await;
    s.block("EWU13").await;
    s.publish(true).await;
    assert_eq!(
        s.numbers(&[berta, group, anna]).await,
        [Some(1), Some(2), Some(3)]
    );

    // Gets riders and with them a category, without being added.
    common::set_registration_status(&s.app.db, &common::open_registration()).await;
    let riders = s.app.add_riders(&s.owner, s.club_id, "Greta", 3).await;
    let response = s
        .app
        .set_group_members(&s.owner, s.club_id, group, &riders, &[])
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert_eq!(s.number(group).await, Some(2));
}

#[tokio::test]
async fn an_act_keeps_its_number_in_the_final() {
    let s = setup().await;
    let (_, anna) = s.act("Anna", 2015).await;
    s.block("EWU13").await;
    s.final_block().await;
    s.publish(true).await;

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

    assert_eq!(
        s.predicted().await,
        [(json!(anna), json!(1)), (json!(anna), json!(1))]
    );
}

#[tokio::test]
async fn the_migration_numbers_a_published_start_list_in_planned_order() {
    let s = setup().await;
    // Born 2009 is EWU19, of no heat; 2015 (EWU13) is of the heat "JE EW".
    let (_, anna) = s.act("Anna", 2015).await;
    let (_, berta) = s.act("Berta", 2009).await;
    let (_, carla) = s.act("Carla", 2009).await;
    let group = s.app.create_group(&s.owner, s.club_id, "Die Räder").await;
    // JE EW skips its Vorlauf: Anna starts in the final, planned first.
    sqlx::query("UPDATE heats SET skip = TRUE WHERE name = 'JE EW'")
        .execute(&s.app.db)
        .await
        .unwrap();
    // Neither the category order nor the final's block comes first.
    s.block("EWU13").await;
    s.block("EWU19").await;
    s.final_block().await;
    let block = s.get("/api/query/list_timeplan").await[1]["id"].clone();
    s.command(
        "set_block_order",
        json!({
            "timeplan_id": block,
            "slots": [{ "Act": { "act_id": carla } }, { "Act": { "act_id": berta } }],
        }),
    )
    .await;
    let migrator = sqlx::migrate!("./migrations");
    let migrate_again = async || {
        migrator.undo(&s.app.db, BEFORE).await.unwrap();
        migrator.run(&s.app.db).await.unwrap();
        s.numbers(&[carla, berta, anna, group]).await
    };
    assert_eq!(migrate_again().await, [None; 4]);

    common::set_startlist_published(&s.app.db, true).await;
    assert_eq!(
        migrate_again().await,
        [Some(1), Some(2), Some(3), Some(4)]
    );
}
