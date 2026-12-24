//! The award ceremony (ADR 0043): groups, places, and what the info board's
//! ceremony screen shows.

mod common;

use axum::http::StatusCode;
use common::TestApp;
use einrad_server::{
    ids::ActId,
    live::{Event, Topic},
    player::ControllerMessage,
};
use serde_json::{Value, json};

struct Ceremony {
    app: TestApp,
    admin: String,
    jury_lead: String,
    /// Max, Erika and Paula.
    acts: [ActId; 3],
}

impl Ceremony {
    /// Three single acts of one category, a break image state on a running
    /// award entry, followed by another one.
    async fn start() -> Self {
        let app = TestApp::new(common::in_memory_migrated().await).await;
        let admin = app.create_admin().await;
        let (owner, club) = app.create_club_owner("Ute Beispiel", "RSV Beispiel").await;
        let mut acts = vec![];
        for name in ["Max", "Erika", "Paula"] {
            acts.push(app.add_single_act(&owner, club, name).await);
        }
        let user = app.create_user_with_roles("Jury", &["jury_lead"]).await;
        let jury_lead = app.cookie_for(user);
        sqlx::query("DELETE FROM timeplan")
            .execute(&app.db)
            .await
            .unwrap();
        let ceremony = Self {
            app,
            admin,
            jury_lead,
            acts: acts.try_into().unwrap(),
        };
        for label in ["Siegerehrung", "Ehrung der Jury"] {
            ceremony
                .ok(
                    "/api/command/add_timeplan_entry",
                    json!({ "kind": "custom", "label": label, "duration_seconds": 600,
                        "earliest_start_time": "2026-04-19T09:00:00Z" }),
                )
                .await;
        }
        ceremony
            .ok("/api/command/timeplan_forward", json!(null))
            .await;
        ceremony
    }

    async fn ok(&self, command: &str, body: Value) -> Value {
        let response = self.app.post(command, body, Some(&self.admin)).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        response.body
    }

    async fn awards(&self) -> Value {
        let response = self
            .app
            .get("/api/query/get_awards", Some(&self.admin))
            .await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        response.body
    }

    /// Exactly what a board is sent; asked without its own login rights.
    async fn board(&self) -> Value {
        let response = self
            .app
            .get("/api/query/get_award_screen", Some(&self.jury_lead))
            .await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        response.body["screen"].clone()
    }

    async fn group(&self, name: &str) -> Value {
        self.ok(
            "/api/command/save_award_group",
            json!({ "id": null, "name": name }),
        )
        .await["id"]
            .clone()
    }

    /// Adds the act to the group with `place` and returns the entry's id.
    async fn entry(&self, group: &Value, act_id: ActId, place: Option<i64>) -> Value {
        self.app
            .player_hub
            .command(ControllerMessage::QueueAdd {
                act_id,
                group_id: Some(serde_json::from_value(group.clone()).unwrap()),
            })
            .await
            .unwrap();
        let id = self.awards().await["queue"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["group_id"] == *group && e["act_id"] == json!(act_id))
            .unwrap()["id"]
            .clone();
        self.ok(
            "/api/command/set_award_place",
            json!({ "entry_id": id, "place": place }),
        )
        .await;
        id
    }

    /// "Weiter" as a page that saw `awards` sends it.
    async fn next(&self, awards: &Value) {
        self.ok(
            "/api/command/show_award",
            json!({ "from": awards["screen"], "to": awards["next"] }),
        )
        .await;
    }

    /// The group name and place the board shows.
    async fn shows(&self) -> (Value, Value) {
        let screen = self.board().await;
        (screen["group"].clone(), screen["entry"]["place"].clone())
    }
}

#[tokio::test]
async fn weiter_walks_through_the_groups_one_step_at_a_time() {
    let ceremony = Ceremony::start().await;
    let [max, erika, paula] = ceremony.acts;
    let first = ceremony.group("U15").await;
    ceremony.entry(&first, max, Some(1)).await;
    ceremony.entry(&first, erika, Some(2)).await;
    ceremony.entry(&first, paula, Some(2)).await;
    ceremony.group("Ohne Plätze").await;
    let second = ceremony.group("Finale").await;
    // The same act wins another place in a final.
    ceremony.entry(&second, max, Some(3)).await;

    assert_eq!(ceremony.board().await, Value::Null);
    let steps = [
        (json!("U15"), json!(null)),
        (json!("U15"), json!(2)),
        (json!("U15"), json!(2)),
        (json!("U15"), json!(1)),
        (json!(null), json!(null)),
        (json!("Finale"), json!(null)),
        (json!("Finale"), json!(3)),
        (json!(null), json!(null)),
    ];
    for step in steps {
        let seen = ceremony.awards().await;
        // Two people pressing at the same moment advance one step.
        tokio::join!(ceremony.next(&seen), ceremony.next(&seen));
        assert_eq!(ceremony.shows().await, step);
    }
    let awards = ceremony.awards().await;
    assert_eq!(awards["next"], Value::Null);
    let done: Vec<&Value> = awards["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| &g["done"])
        .collect();
    assert_eq!(done, [&json!(true), &json!(false), &json!(true)]);

    // Showing a group's title again opens it for "Weiter".
    let title = json!({ "group_id": first, "entry_id": null });
    ceremony
        .ok(
            "/api/command/show_award",
            json!({ "from": null, "to": title }),
        )
        .await;
    assert_eq!(ceremony.awards().await["groups"][0]["done"], false);
    // So a rehearsal can be repeated: "Weiter" starts with it again.
    ceremony
        .ok(
            "/api/command/show_award",
            json!({ "from": title, "to": null }),
        )
        .await;
    assert_eq!(ceremony.awards().await["next"], title);
}

#[tokio::test]
async fn the_board_gets_only_what_is_shown_and_what_the_event_shows() {
    let ceremony = Ceremony::start().await;
    let [max, erika, _] = ceremony.acts;
    let group = ceremony.group("U15").await;
    ceremony.entry(&group, max, Some(1)).await;
    let second = ceremony.entry(&group, erika, Some(2)).await;
    let to = json!({ "group_id": group, "entry_id": second });
    ceremony
        .ok("/api/command/show_award", json!({ "from": null, "to": to }))
        .await;

    let screen = ceremony.board().await;
    assert_eq!(screen["entry"]["place"], 2);
    assert_eq!(screen["entry"]["names"], json!(["Erika Muster"]));
    assert_eq!(screen["entry"]["clubs"], json!(["RSV Beispiel"]));
    assert_eq!(screen["entry"]["photos"], json!([]));
    assert!(!screen.to_string().contains("Max "), "{screen}");

    let switch = |photos: bool, details: bool| {
        let db = &ceremony.app.db;
        async move {
            sqlx::query("UPDATE competition SET award_show_photos = ?, award_show_details = ?")
                .bind(photos)
                .bind(details)
                .execute(db)
                .await
                .unwrap();
        }
    };
    switch(false, true).await;
    let screen = ceremony.board().await;
    assert_eq!(screen["entry"]["photos"], Value::Null);
    assert_eq!(screen["entry"]["place"], 2);
    switch(true, false).await;
    // Without a photo there is nothing to show: the group's title stands.
    assert_eq!(ceremony.board().await["entry"], Value::Null);
    let originals = ceremony.app.data_path().join("photos/original");
    std::fs::create_dir_all(&originals).unwrap();
    std::fs::write(originals.join("a.jpg"), b"photo").unwrap();
    sqlx::query(
        "INSERT INTO kuerfotos (id, act_id, source_kind, source, original_file, resized_file,
            status, created_at)
        VALUES (?, ?, 'url', 'https://example.org/a.jpg', 'a.jpg', 'a.jpg', 'available',
            '2027-02-13 12:00:00+00:00')",
    )
    .bind(uuid::Uuid::now_v7())
    .bind(erika)
    .execute(&ceremony.app.db)
    .await
    .unwrap();
    let screen = ceremony.board().await;
    assert_eq!(screen["entry"]["photos"].as_array().unwrap().len(), 1);
    assert_eq!(screen["entry"]["place"], Value::Null);
    assert_eq!(screen["entry"]["names"], json!([]));
    assert_eq!(screen["entry"]["clubs"], json!([]));
    assert!(!screen.to_string().contains("Erika"), "{screen}");
    switch(false, false).await;
    let screen = ceremony.board().await;
    assert_eq!(screen["group"], "U15");
    assert_eq!(screen["entry"], Value::Null);
}

#[tokio::test]
async fn the_jury_lead_enters_places_but_controls_neither_screen_nor_music() {
    let ceremony = Ceremony::start().await;
    let group = ceremony.group("U15").await;
    let entry = ceremony.entry(&group, ceremony.acts[0], None).await;
    let post = async |command: &str, body: Value| {
        ceremony
            .app
            .post(command, body, Some(&ceremony.jury_lead))
            .await
            .status
    };
    let place = json!({ "entry_id": entry, "place": 3 });
    assert_eq!(
        post("/api/command/set_award_place", place).await,
        StatusCode::OK
    );
    let awards = ceremony
        .app
        .get("/api/query/get_awards", Some(&ceremony.jury_lead))
        .await;
    assert_eq!(awards.body["queue"][0]["place"], 3);
    for (command, body) in [
        (
            "/api/command/show_award",
            json!({ "from": null, "to": null }),
        ),
        ("/api/command/create_award_groups", json!(null)),
        (
            "/api/command/save_award_group",
            json!({ "id": null, "name": "U17" }),
        ),
        (
            "/api/command/move_award_group",
            json!({ "id": group, "to": 0 }),
        ),
        ("/api/command/delete_award_group", json!({ "id": group })),
    ] {
        assert_eq!(
            post(command, body).await,
            StatusCode::FORBIDDEN,
            "{command}"
        );
    }
    // Places never go to anyone else.
    let user = ceremony
        .app
        .create_user_with_roles("Ansage", &["moderation"])
        .await;
    let moderation = ceremony.app.cookie_for(user);
    for cookie in [Some(moderation.as_str()), None] {
        let response = ceremony.app.get("/api/query/get_awards", cookie).await;
        assert_ne!(response.status, StatusCode::OK);
    }
    let zero = json!({ "entry_id": entry, "place": 0 });
    assert_eq!(
        post("/api/command/set_award_place", zero).await,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn what_is_deleted_or_over_leaves_the_board_for_good() {
    let ceremony = Ceremony::start().await;
    let [max, erika, _] = ceremony.acts;
    let group = ceremony.group("U15").await;
    let winner = ceremony.entry(&group, max, Some(1)).await;
    let second = ceremony.entry(&group, erika, Some(2)).await;
    let show = async |entry: &Value| {
        let from = ceremony.awards().await["screen"].clone();
        let to = json!({ "group_id": group, "entry_id": entry });
        ceremony
            .ok("/api/command/show_award", json!({ "from": from, "to": to }))
            .await;
    };

    // A place taken away leaves the title; removing the entry, "Siegerehrung".
    show(&winner).await;
    ceremony
        .ok(
            "/api/command/set_award_place",
            json!({ "entry_id": winner, "place": null }),
        )
        .await;
    assert_eq!(ceremony.shows().await, (json!("U15"), json!(null)));
    // Entered again, it doesn't come back by itself.
    ceremony
        .ok(
            "/api/command/set_award_place",
            json!({ "entry_id": winner, "place": 1 }),
        )
        .await;
    assert_eq!(ceremony.shows().await, (json!("U15"), json!(null)));
    show(&second).await;
    let mut events = ceremony.app.live.subscribe();
    ceremony
        .app
        .player_hub
        .command(ControllerMessage::QueueRemove {
            id: serde_json::from_value(second.clone()).unwrap(),
        })
        .await
        .unwrap();
    // The info board hears of it.
    assert_eq!(events.try_recv(), Ok(Event::Changed(Topic::Timeplan)));
    assert_eq!(ceremony.board().await, Value::Null);

    // "Leeren" keeps the groups' acts and their places.
    ceremony
        .app
        .player_hub
        .command(ControllerMessage::QueueClear)
        .await
        .unwrap();
    assert_eq!(
        ceremony.awards().await["queue"].as_array().unwrap().len(),
        1
    );

    // Leaving the entry ends what is shown, also after going back.
    let title = json!(null);
    show(&title).await;
    ceremony
        .ok("/api/command/timeplan_forward", json!(null))
        .await;
    assert_eq!(ceremony.board().await, Value::Null);
    ceremony
        .ok("/api/command/timeplan_backward", json!(null))
        .await;
    assert_eq!(ceremony.board().await, Value::Null);

    show(&title).await;
    ceremony
        .ok("/api/command/delete_award_group", json!({ "id": group }))
        .await;
    assert_eq!(ceremony.board().await, Value::Null);
    assert_eq!(ceremony.awards().await["queue"], json!([]));
}

#[tokio::test]
async fn groups_are_taken_over_from_categories_once() {
    let ceremony = Ceremony::start().await;
    ceremony
        .ok("/api/command/create_award_groups", json!(null))
        .await;
    let awards = ceremony.awards().await;
    let groups = awards["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 1, "one category has acts: {awards}");
    // Named as on the board elsewhere, not by the category's code.
    let description: String = sqlx::query_scalar(
        "SELECT description FROM categories WHERE id = (SELECT category_id FROM view_act LIMIT 1)",
    )
    .fetch_one(&ceremony.app.db)
    .await
    .unwrap();
    assert_eq!(groups[0]["name"], description);
    assert_eq!(awards["queue"].as_array().unwrap().len(), 3);

    // Groups move in the ceremony's order.
    let own = ceremony.group("Sonderpreis").await;
    ceremony
        .ok(
            "/api/command/move_award_group",
            json!({ "id": own, "to": 0 }),
        )
        .await;
    assert_eq!(ceremony.awards().await["groups"][0]["id"], own);
    ceremony
        .ok("/api/command/delete_award_group", json!({ "id": own }))
        .await;

    // Renamed groups and places stay, nothing is doubled.
    let id = groups[0]["id"].clone();
    ceremony
        .ok(
            "/api/command/save_award_group",
            json!({ "id": id, "name": "Die Kleinen" }),
        )
        .await;
    let entry = awards["queue"][0]["id"].clone();
    ceremony
        .ok(
            "/api/command/set_award_place",
            json!({ "entry_id": entry, "place": 1 }),
        )
        .await;
    ceremony
        .ok("/api/command/create_award_groups", json!(null))
        .await;
    let again = ceremony.awards().await;
    assert_eq!(again["groups"].as_array().unwrap().len(), 1);
    assert_eq!(again["groups"][0]["name"], "Die Kleinen");
    assert_eq!(again["queue"].as_array().unwrap().len(), 3);
    assert_eq!(again["queue"][0]["place"], 1);
}
