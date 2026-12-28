//! Info board states (ADR 0041): managed by the organizer team, chosen per
//! custom entry and per break inside a start block.

mod common;

use axum::http::StatusCode;
use common::{TestApp, TestResponse};
use einrad_server::{config::CompetitionFile, seed};
use serde_json::{Value, json};

async fn setup() -> (TestApp, String) {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    (app, admin)
}

async fn states(app: &TestApp, admin: &str) -> Vec<Value> {
    let response = app
        .get("/api/query/list_info_board_states", Some(admin))
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    response.body.as_array().unwrap().clone()
}

async fn state(app: &TestApp, admin: &str, name: &str) -> Value {
    states(app, admin)
        .await
        .into_iter()
        .find(|s| s["name"] == name)
        .unwrap_or_else(|| panic!("no state {name}"))
}

async fn command(app: &TestApp, admin: &str, name: &str, body: Value) -> TestResponse {
    app.post(name, body, Some(admin)).await
}

async fn ok(app: &TestApp, admin: &str, name: &str, body: Value) -> Value {
    let response = command(app, admin, name, body).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    response.body
}

fn refused(response: &TestResponse, message: &str) {
    assert_eq!(
        response.status,
        StatusCode::BAD_REQUEST,
        "{:?}",
        response.body
    );
    assert!(
        response.body.to_string().contains(message),
        "expected {message} in {:?}",
        response.body
    );
}

async fn add_state(app: &TestApp, admin: &str, name: &str, blocks: &[&str]) -> Value {
    let body = json!({ "id": null, "name": name, "mode": "together", "blocks": blocks });
    ok(app, admin, "/api/command/save_info_board_state", body).await["id"].clone()
}

async fn listed(app: &TestApp, admin: &str) -> Vec<Value> {
    let response = app.get("/api/query/list_timeplan", Some(admin)).await;
    response.body.as_array().unwrap().clone()
}

async fn predicted(app: &TestApp) -> Vec<Value> {
    let response = app.get("/api/query/predict_timeplan", None).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    response.body["items"].as_array().unwrap().clone()
}

/// The blocks the prediction gives the custom entry `label`.
async fn entry_blocks(app: &TestApp, label: &str) -> Value {
    predicted(app)
        .await
        .iter()
        .find(|i| i["timeplan_entry"]["Custom"]["label"] == label)
        .unwrap()["timeplan_entry"]["Custom"]["info_board"]["blocks"]
        .clone()
}

fn custom_entry(label: &str, state: Option<&Value>) -> Value {
    json!({ "label": label, "duration_seconds": 600, "info_board_state_id": state })
}

#[tokio::test]
async fn the_four_states_are_there_from_the_start() {
    let (app, admin) = setup().await;
    let states: Vec<(String, Value, bool)> = states(&app, &admin)
        .await
        .into_iter()
        .map(|s| {
            (
                s["name"].as_str().unwrap().to_owned(),
                s["blocks"].clone(),
                s["is_default"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        states,
        [
            ("Bild + Uhr".into(), json!(["break_image", "clock"]), false),
            ("Countdown".into(), json!(["countdown"]), true),
            ("Nur Uhr".into(), json!(["clock"]), false),
            (
                "Siegerehrung".into(),
                json!(["award", "break_image", "clock"]),
                true
            ),
        ]
    );
}

#[tokio::test]
async fn a_state_is_created_changed_and_deleted() {
    let (app, admin) = setup().await;
    let id = add_state(&app, &admin, "Fotos", &["random_photos", "clock"]).await;
    let body = json!({ "id": id, "name": "Pause mit Fotos", "mode": "rotation",
        "rotation_seconds": 15, "blocks": ["next_item", "random_photos"] });
    ok(&app, &admin, "/api/command/save_info_board_state", body).await;

    let saved = state(&app, &admin, "Pause mit Fotos").await;
    assert_eq!(saved["id"], id);
    assert_eq!(saved["mode"], "rotation");
    assert_eq!(saved["rotation_seconds"], 15);
    assert_eq!(saved["blocks"], json!(["next_item", "random_photos"]));

    ok(
        &app,
        &admin,
        "/api/command/delete_info_board_state",
        json!({ "id": id }),
    )
    .await;
    assert_eq!(states(&app, &admin).await.len(), 4);
}

/// A state's heading and the sidebar next to it: on unless switched off.
#[tokio::test]
async fn a_state_shows_name_and_sidebar_unless_switched_off() {
    let (app, admin) = setup().await;
    for state in states(&app, &admin).await {
        assert_eq!(flags(&state), json!([true, true]), "{state}");
    }
    add_state(&app, &admin, "Ohne Angabe", &["clock"]).await;
    assert_eq!(
        flags(&state(&app, &admin, "Ohne Angabe").await),
        json!([true, true])
    );

    let mut body = json!({ "name": "Voll", "mode": "together", "blocks": ["clock"],
        "show_name": false, "show_sidebar": false });
    let id = ok(
        &app,
        &admin,
        "/api/command/save_info_board_state",
        body.clone(),
    )
    .await["id"]
        .clone();
    assert_eq!(
        flags(&state(&app, &admin, "Voll").await),
        json!([false, false])
    );
    body["id"] = id.clone();
    body["show_name"] = json!(true);
    ok(&app, &admin, "/api/command/save_info_board_state", body).await;
    assert_eq!(
        flags(&state(&app, &admin, "Voll").await),
        json!([true, false])
    );

    // The board gets them for a custom entry and for a break.
    ok(
        &app,
        &admin,
        "/api/command/add_timeplan_entry",
        custom_entry("Ansprache", Some(&id)),
    )
    .await;
    let block = listed(&app, &admin).await[0]["id"].clone();
    ok(
        &app,
        &admin,
        "/api/command/set_block_order",
        json!({ "timeplan_id": block, "slots": [{ "Break": { "id": null, "label": "Umbau",
            "duration_seconds": 60, "info_board_state_id": id } }] }),
    )
    .await;
    let items = predicted(&app).await;
    let entry = items
        .iter()
        .find(|i| i["timeplan_entry"]["Custom"]["label"] == "Ansprache")
        .unwrap();
    assert_eq!(
        flags(&entry["timeplan_entry"]["Custom"]["info_board"]),
        json!([true, false])
    );
    assert_eq!(
        flags(&items[0]["timeplan_entry"]["Acts"]["slots"][0]["Break"]["info_board"]),
        json!([true, false])
    );
}

fn flags(state: &Value) -> Value {
    json!([state["show_name"], state["show_sidebar"]])
}

#[tokio::test]
async fn invalid_states_are_refused() {
    let (app, admin) = setup().await;
    let save = |name: &str, mode: &str, seconds: Option<i64>, blocks: Value| json!({ "name": name, "mode": mode, "rotation_seconds": seconds, "blocks": blocks });
    for (body, message) in [
        (save(" ", "together", None, json!(["clock"])), "Namen"),
        (save("A", "together", None, json!([])), "Baustein"),
        (
            save("A", "together", None, json!(["clock", "clock"])),
            "einmal",
        ),
        (save("A", "rotation", None, json!(["clock"])), "Dauer"),
        (save("A", "together", Some(5), json!(["clock"])), "Dauer"),
        (save("Nur Uhr", "together", None, json!(["clock"])), "Namen"),
    ] {
        refused(
            &command(&app, &admin, "/api/command/save_info_board_state", body).await,
            message,
        );
    }
}

#[tokio::test]
async fn only_organizers_manage_states() {
    let (app, admin) = setup().await;
    let id = state(&app, &admin, "Nur Uhr").await["id"].clone();
    let music = app
        .create_user_with_roles("Musik", &["music_control"])
        .await;
    let music = app.cookie_for(music);
    let body = json!({ "name": "A", "mode": "together", "blocks": ["clock"] });
    for response in [
        command(&app, &music, "/api/command/save_info_board_state", body).await,
        command(
            &app,
            &music,
            "/api/command/delete_info_board_state",
            json!({ "id": id }),
        )
        .await,
        app.get("/api/query/list_info_board_states", Some(&music))
            .await,
    ] {
        assert_eq!(response.status, StatusCode::FORBIDDEN);
    }
}

#[tokio::test]
async fn a_used_state_and_the_default_states_stay() {
    let (app, admin) = setup().await;
    let id = add_state(&app, &admin, "Fotos", &["random_photos"]).await;
    ok(
        &app,
        &admin,
        "/api/command/add_timeplan_entry",
        custom_entry("Begrüßung", Some(&id)),
    )
    .await;
    let block = listed(&app, &admin).await[0]["id"].clone();
    ok(
        &app,
        &admin,
        "/api/command/set_block_order",
        json!({ "timeplan_id": block, "slots": [{ "Break": {
            "id": null, "label": "Umbau", "duration_seconds": 60,
            "info_board_state_id": id,
        } }] }),
    )
    .await;

    let response = command(
        &app,
        &admin,
        "/api/command/delete_info_board_state",
        json!({ "id": id }),
    )
    .await;
    refused(&response, "Begrüßung");
    refused(&response, "Umbau (EMU11)");

    for name in ["Siegerehrung", "Countdown"] {
        let id = state(&app, &admin, name).await["id"].clone();
        refused(
            &command(
                &app,
                &admin,
                "/api/command/delete_info_board_state",
                json!({ "id": id }),
            )
            .await,
            "Standardzustand",
        );
        let renamed =
            json!({ "id": id, "name": "Anders", "mode": "together", "blocks": ["clock"] });
        refused(
            &command(&app, &admin, "/api/command/save_info_board_state", renamed).await,
            "Standardzustand",
        );
    }
}

#[tokio::test]
async fn custom_entries_get_the_chosen_state_and_keep_it() {
    let (app, admin) = setup().await;
    let clock = state(&app, &admin, "Nur Uhr").await["id"].clone();
    let added = ok(
        &app,
        &admin,
        "/api/command/add_timeplan_entry",
        custom_entry("Begrüßung", None),
    )
    .await;
    assert_eq!(
        entry_blocks(&app, "Begrüßung").await,
        json!(["award", "break_image", "clock"])
    );

    let mut edit = custom_entry("Begrüßung", Some(&clock));
    edit["id"] = added["id"].clone();
    ok(
        &app,
        &admin,
        "/api/command/edit_timeplan_entry",
        edit.clone(),
    )
    .await;
    assert_eq!(entry_blocks(&app, "Begrüßung").await, json!(["clock"]));
    // Without one it keeps its state.
    edit["info_board_state_id"] = Value::Null;
    ok(&app, &admin, "/api/command/edit_timeplan_entry", edit).await;
    let entry = listed(&app, &admin)
        .await
        .into_iter()
        .find(|e| e["id"] == added["id"])
        .unwrap();
    assert_eq!(entry["info_board_state_id"], clock);

    // Editing the state changes what the entry shows.
    let body = json!({ "id": clock, "name": "Nur Uhr", "mode": "together",
        "blocks": ["clock", "countdown"] });
    ok(&app, &admin, "/api/command/save_info_board_state", body).await;
    assert_eq!(
        entry_blocks(&app, "Begrüßung").await,
        json!(["clock", "countdown"])
    );

    // A start block has none.
    assert_eq!(
        listed(&app, &admin).await[0]["info_board_state_id"],
        Value::Null
    );
}

#[tokio::test]
async fn an_unknown_state_is_refused() {
    let (app, admin) = setup().await;
    let unknown = json!("0192aaaa-0000-7000-8000-000000000000");
    let response = command(
        &app,
        &admin,
        "/api/command/add_timeplan_entry",
        custom_entry("Begrüßung", Some(&unknown)),
    )
    .await;
    refused(&response, "Zustand");
    let block = listed(&app, &admin).await[0]["id"].clone();
    let slots = json!([{ "Break": { "id": null, "label": "Umbau", "duration_seconds": 60,
        "info_board_state_id": unknown } }]);
    let response = command(
        &app,
        &admin,
        "/api/command/set_block_order",
        json!({ "timeplan_id": block, "slots": slots }),
    )
    .await;
    refused(&response, "Zustand");
}

#[tokio::test]
async fn breaks_get_a_countdown_or_the_chosen_state() {
    let (app, admin) = setup().await;
    let clock = state(&app, &admin, "Nur Uhr").await["id"].clone();
    let block = listed(&app, &admin).await[0]["id"].clone();
    let order = |id: Value, state: Value| {
        json!({ "timeplan_id": block, "slots": [{ "Break": { "id": id, "label": "Umbau",
            "duration_seconds": 60, "info_board_state_id": state } }] })
    };
    let pause = || async {
        predicted(&app).await[0]["timeplan_entry"]["Acts"]["slots"][0]["Break"].clone()
    };
    ok(
        &app,
        &admin,
        "/api/command/set_block_order",
        order(Value::Null, Value::Null),
    )
    .await;
    let added = pause().await;
    assert_eq!(added["info_board"]["blocks"], json!(["countdown"]));

    ok(
        &app,
        &admin,
        "/api/command/set_block_order",
        order(added["id"].clone(), clock.clone()),
    )
    .await;
    assert_eq!(pause().await["info_board"]["id"], clock);
    ok(
        &app,
        &admin,
        "/api/command/set_block_order",
        order(added["id"].clone(), Value::Null),
    )
    .await;
    assert_eq!(pause().await["info_board"]["id"], clock);
}

const OWN_STATES: &str = r#"
[[info_board_states]]
name = "Wechsel"
mode = "rotation"
rotation_seconds = 8
blocks = ["random_photos", "next_item"]

[[timeplan]]
label = "Begrüßung"
duration_minutes = 5
info_board_state = "Wechsel"
earliest_start = 2027-06-05T09:00:00+02:00
"#;

/// The test competition's `[competition]` with `rest` as everything else.
fn file_with(rest: &str) -> CompetitionFile {
    let file = include_str!("fixtures/competition.toml");
    let competition = &file[..file.find("[[categories]]").unwrap()];
    CompetitionFile::parse(&format!("{competition}{rest}")).unwrap()
}

#[tokio::test]
async fn a_replace_takes_the_files_states_and_the_export_keeps_them() {
    let (app, admin) = setup().await;
    add_state(&app, &admin, "Eigener", &["clock"]).await;
    seed::apply(&app.db, Some(&file_with(OWN_STATES)), true)
        .await
        .unwrap();

    let names: Vec<Value> = states(&app, &admin)
        .await
        .into_iter()
        .map(|s| s["name"].clone())
        .collect();
    assert_eq!(names, ["Countdown", "Siegerehrung", "Wechsel"]);
    assert_eq!(
        entry_blocks(&app, "Begrüßung").await,
        json!(["random_photos", "next_item"])
    );

    // Exported and imported again, nothing changes.
    let export = app.get("/api/query/export_competition", Some(&admin)).await;
    let file = export.body.as_str().unwrap();
    assert!(file.contains("info_board_state = \"Wechsel\""), "{file}");
    let preview = seed::preview(&app.db, &CompetitionFile::parse(file).unwrap())
        .await
        .unwrap();
    assert_eq!(preview.changes, []);
}

#[tokio::test]
async fn a_file_switches_name_and_sidebar_and_the_export_keeps_that() {
    let (app, admin) = setup().await;
    seed::apply(&app.db, Some(&file_with(OWN_STATES)), true)
        .await
        .unwrap();
    assert_eq!(
        flags(&state(&app, &admin, "Wechsel").await),
        json!([true, true])
    );

    // Only a switch changed: still a change.
    let hidden = OWN_STATES.replace(
        "rotation_seconds = 8",
        "rotation_seconds = 8\nshow_name = false\nshow_sidebar = false",
    );
    let preview = seed::preview(&app.db, &file_with(&hidden)).await.unwrap();
    assert!(!preview.changes.is_empty());
    seed::apply(&app.db, Some(&file_with(&hidden)), true)
        .await
        .unwrap();
    assert_eq!(
        flags(&state(&app, &admin, "Wechsel").await),
        json!([false, false])
    );

    let export = app.get("/api/query/export_competition", Some(&admin)).await;
    let file = CompetitionFile::parse(export.body.as_str().unwrap()).unwrap();
    let preview = seed::preview(&app.db, &file).await.unwrap();
    assert_eq!(preview.changes, []);
    seed::apply(&app.db, Some(&file), true).await.unwrap();
    assert_eq!(
        flags(&state(&app, &admin, "Wechsel").await),
        json!([false, false])
    );
}

#[tokio::test]
async fn a_file_without_states_keeps_them_and_show_photos_false_is_the_clock() {
    let (app, admin) = setup().await;
    add_state(&app, &admin, "Eigener", &["clock"]).await;
    let old = r#"
[[timeplan]]
label = "Ansprache"
duration_minutes = 5
show_photos = false
earliest_start = 2027-06-05T09:00:00+02:00
"#;
    seed::apply(&app.db, Some(&file_with(old)), true)
        .await
        .unwrap();

    assert_eq!(states(&app, &admin).await.len(), 5);
    assert_eq!(entry_blocks(&app, "Ansprache").await, json!(["clock"]));
}

/// The switch meant nothing on a start block, so it is dropped there.
#[tokio::test]
async fn an_old_start_block_with_show_photos_false_still_loads() {
    let (app, admin) = setup().await;
    let old = r#"
[[timeplan]]
kind = "acts"
label = "Schaulaufen"
show_photos = false
earliest_start = 2027-06-05T09:00:00+02:00
"#;
    seed::apply(&app.db, Some(&file_with(old)), true)
        .await
        .unwrap();

    let export = app.get("/api/query/export_competition", Some(&admin)).await;
    let file = export.body.as_str().unwrap();
    assert!(file.contains("Schaulaufen"), "{file}");
}

#[tokio::test]
async fn a_file_naming_an_unknown_state_is_refused() {
    let (app, _) = setup().await;
    let file = file_with(
        r#"
[[timeplan]]
label = "Ansprache"
duration_minutes = 5
info_board_state = "Gibt es nicht"
"#,
    );
    let error = seed::apply(&app.db, Some(&file), true).await.unwrap_err();
    assert!(error.contains("Gibt es nicht"), "{error}");
}
