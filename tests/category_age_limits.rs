//! The public timeplan and startlist carry each act's category age limits
//! (#471), so clients can show an age group like `U11` or `15+`.

mod common;

use common::TestApp;
use einrad_server::ids::ActId;
use serde_json::{Value, json};

async fn set_ages(app: &TestApp, name: &str, min_age: Option<f64>, under_age: Option<f64>) {
    sqlx::query("UPDATE categories SET min_age = ?, under_age = ? WHERE name = ?")
        .bind(min_age)
        .bind(under_age)
        .bind(name)
        .execute(&app.db)
        .await
        .unwrap();
}

/// The category name of the act.
async fn category_of(app: &TestApp, act: ActId) -> String {
    let response = app
        .get(&format!("/api/query/get_act?act_id={act}"), None)
        .await;
    response.body["category"].as_str().unwrap().to_string()
}

/// The act's category ages as the startlist shows them.
async fn startlist_ages(app: &TestApp, act: ActId) -> (Value, Value) {
    let response = app.get("/api/query/startlist", None).await;
    let acts = response.body.as_array().unwrap();
    let entry = acts.iter().find(|a| a["id"] == json!(act)).unwrap();
    (entry["min_age"].clone(), entry["under_age"].clone())
}

/// The act's category ages as the predicted timeplan shows them.
async fn timeplan_ages(app: &TestApp, act: ActId) -> (Value, Value) {
    let response = app.get("/api/query/predict_timeplan", None).await;
    for item in response.body["items"].as_array().unwrap() {
        let Some(slots) = item["timeplan_entry"]["Acts"]["slots"].as_array() else {
            continue;
        };
        for slot in slots {
            if let Some(entry) = slot.get("Act")
                && entry["id"] == json!(act)
            {
                return (entry["min_age"].clone(), entry["under_age"].clone());
            }
        }
    }
    panic!("act {act} not in the timeplan");
}

#[tokio::test]
async fn startlist_and_timeplan_expose_the_category_age_limits() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let (cookie, club_id) = app.create_club_owner("Owner", "RSV").await;
    let mut acts = Vec::new();
    for (name, born) in [
        ("Anna", "2018-05-01"),
        ("Berta", "2013-05-01"),
        ("Carla", "1990-05-01"),
    ] {
        let mut body = common::rider_body(club_id, name, true, false);
        // The third act is in a male category, apart from the second's.
        let male = name == "Carla";
        body["single_male"] = json!(male);
        body["single_female"] = json!(!male);
        body["birthdate"] = json!(format!("{born}T00:00:00.000Z"));
        let rider = app.add_rider(&cookie, body).await;
        acts.push(app.act_of(rider).await);
    }
    // One category of each shape of limits.
    let only_under = category_of(&app, acts[0]).await;
    let only_min = category_of(&app, acts[1]).await;
    let neither = category_of(&app, acts[2]).await;
    set_ages(&app, &only_under, None, Some(11.0)).await;
    set_ages(&app, &only_min, Some(11.0), None).await;
    set_ages(&app, &neither, None, None).await;

    for (act, expected) in [
        (acts[0], (json!(null), json!(11.0))),
        (acts[1], (json!(11.0), json!(null))),
        (acts[2], (json!(null), json!(null))),
    ] {
        assert_eq!(startlist_ages(&app, act).await, expected, "startlist {act}");
        assert_eq!(timeplan_ages(&app, act).await, expected, "timeplan {act}");
    }
}
