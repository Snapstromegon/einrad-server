//! The flat order of the timeplan (#627): the same times and states as
//! `predict_timeplan`, in the order things start in.

mod common;

use axum::http::StatusCode;
use common::{TestApp, rider_body};
use einrad_server::ids::{ActId, ClubId};
use serde_json::{Value, json};

/// Far ahead, so predictions don't depend on when the test runs.
const START: &str = "2099-04-19T09:00:00Z";

async fn single(app: &TestApp, owner: &str, club_id: ClubId, name: &str, born: &str) -> ActId {
    let mut body = rider_body(club_id, name, true, false);
    body["single_male"] = json!(false);
    body["single_female"] = json!(true);
    body["birthdate"] = json!(format!("{born}-05-01T00:00:00.000Z"));
    let rider = app.add_rider(owner, body).await;
    app.act_of(rider).await
}

async fn get(app: &TestApp, uri: &str, cookie: Option<&str>) -> Value {
    let response = app.get(uri, cookie).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    response.body
}

async fn command(app: &TestApp, admin: &str, name: &str, body: Value) {
    let response = app
        .post(&format!("/api/command/{name}"), body, Some(admin))
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
}

fn items(flow: &Value) -> &[Value] {
    flow["streams"][0]["items"].as_array().unwrap()
}

/// Two EWU13 acts, a break inside that block, an internal entry and a block
/// without acts.
async fn planned_app() -> (TestApp, String, Vec<ActId>) {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let admin = app.create_admin().await;
    let (owner, club_id) = app.create_club_owner("Owner", "RSV").await;
    let acts = vec![
        single(&app, &owner, club_id, "Anna", "2015").await,
        single(&app, &owner, club_id, "Berta", "2015").await,
    ];
    for entry in get(&app, "/api/query/list_timeplan", None)
        .await
        .as_array()
        .unwrap()
    {
        command(
            &app,
            &admin,
            "delete_timeplan_entry",
            json!({ "id": entry["id"] }),
        )
        .await;
    }
    for entry in [
        json!({ "category": "EWU13", "earliest_start_time": START }),
        json!({ "category": "EMU11" }),
        json!({ "label": "Orga", "duration_seconds": 600, "internal": true }),
    ] {
        command(&app, &admin, "add_timeplan_entry", entry).await;
    }
    let block = get(&app, "/api/query/list_timeplan", None).await[0]["id"].clone();
    command(
        &app,
        &admin,
        "set_block_order",
        json!({ "timeplan_id": block, "slots": [
            { "Act": { "act_id": acts[0] } },
            { "Break": { "id": null, "label": "Boden wischen", "duration_seconds": 120 } },
            { "Act": { "act_id": acts[1] } },
        ] }),
    )
    .await;
    (app, admin, acts)
}

#[tokio::test]
async fn lists_everything_in_order_with_the_predicted_times() {
    let (app, admin, acts) = planned_app().await;
    let flow = get(&app, "/api/query/timeplan_flow", Some(&admin)).await;
    let prediction = get(&app, "/api/query/predict_timeplan", Some(&admin)).await;

    let kinds: Vec<&str> = items(&flow)
        .iter()
        .map(|i| i["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["warm_up", "act", "break", "act", "entry"]);
    assert_eq!(items(&flow)[1]["act_id"], json!(acts[0]));
    assert_eq!(items(&flow)[4]["internal"], true);
    assert_eq!(flow["delay_seconds"], prediction["offset"]);
    // The empty block has no items but is still named.
    assert_eq!(flow["blocks"].as_array().unwrap().len(), 2);
    assert_eq!(flow["blocks"][1]["name"], "EMU11");

    let slots = &prediction["items"][0]["timeplan_entry"]["Acts"]["slots"];
    for (item, slot) in items(&flow)[1..4].iter().zip(slots.as_array().unwrap()) {
        let slot = slot.get("Act").or(slot.get("Break")).unwrap();
        for field in [
            "status",
            "planned_start",
            "planned_end",
            "predicted_start",
            "predicted_end",
        ] {
            assert_eq!(item[field], slot[field], "{field}");
        }
    }
    let warmup = &items(&flow)[0];
    assert_eq!(
        warmup["planned_start"],
        prediction["items"][0]["planned_start"]
    );
    assert_eq!(warmup["planned_end"], items(&flow)[1]["planned_start"]);
}

#[tokio::test]
async fn the_first_item_not_ended_is_the_current_or_next_one() {
    let (app, admin, _) = planned_app().await;
    let ids = |flow: &Value| -> Vec<String> {
        items(flow)
            .iter()
            .map(|i| i["id"].as_str().unwrap().to_string())
            .collect()
    };
    let before = ids(&get(&app, "/api/query/timeplan_flow", Some(&admin)).await);

    let mut current = vec![];
    for _ in 0..12 {
        let flow = get(&app, "/api/query/timeplan_flow", Some(&admin)).await;
        assert_eq!(ids(&flow), before);
        let mut rest = items(&flow).iter().skip_while(|i| i["status"] == "Ended");
        let next = rest.next();
        assert!(rest.all(|i| i["status"] == "Planned"), "{flow:?}");
        current.push(next.map(|i| {
            format!(
                "{} {}",
                i["kind"].as_str().unwrap(),
                i["status"].as_str().unwrap()
            )
        }));
        command(&app, &admin, "timeplan_forward", json!(null)).await;
        if next.is_none() {
            break;
        }
    }
    let current: Vec<&str> = current.iter().flatten().map(String::as_str).collect();
    assert_eq!(
        current,
        [
            "warm_up Planned",
            "warm_up Started",
            "act Started",
            "break Planned",
            "break Started",
            "act Started",
            "entry Planned",
            "entry Started",
        ]
    );
}

#[tokio::test]
async fn the_public_sees_no_internal_data() {
    let (app, admin, _) = planned_app().await;

    for (uri, cookie) in [
        ("/api/query/timeplan_flow", None),
        ("/api/query/timeplan_flow?public=true", Some(admin.as_str())),
    ] {
        let flow = get(&app, uri, cookie).await;
        assert!(!flow.to_string().contains("Orga"), "{uri}");
        let entry = items(&flow).last().unwrap();
        assert_eq!(entry["label"], "Pause");
        assert_eq!(entry["internal"], false);
    }
}

/// Every slot the prediction shows is one item with the same state and times;
/// every warm-up ends where its block's first start begins.
async fn assert_matches_prediction(app: &TestApp, admin: &str) -> Value {
    let flow = get(app, "/api/query/timeplan_flow", Some(admin)).await;
    let prediction = get(app, "/api/query/predict_timeplan", Some(admin)).await;
    let mut expected = 0;
    let mut never_called = 0;
    for entry in prediction["items"].as_array().unwrap() {
        let Some(slots) = entry["timeplan_entry"]["Acts"]["slots"].as_array() else {
            continue;
        };
        if slots.iter().all(|slot| slot.get("Break").is_some()) {
            continue;
        }
        for slot in slots {
            let (kind, slot) = slot.as_object().unwrap().iter().next().unwrap();
            if entry["status"] == "Ended" && slot["status"] == "Planned" {
                never_called += 1;
                continue;
            }
            expected += 1;
            let id = match (kind.as_str(), slot["rerun"].as_i64()) {
                (_, Some(rerun)) => format!("rerun:{rerun}"),
                ("Act", None) => format!("act:{}", slot["id"].as_str().unwrap()),
                ("Finalist", None) => format!(
                    "finalist:{}:{}",
                    slot["heat_id"].as_str().unwrap(),
                    slot["number"]
                ),
                _ => format!("break:{}", slot["id"]),
            };
            let found: Vec<&Value> = items(&flow).iter().filter(|i| i["id"] == id).collect();
            assert_eq!(found.len(), 1, "{id}");
            assert_eq!(found[0]["block_id"], entry["id"], "{id}");
            for field in [
                "status",
                "planned_start",
                "planned_end",
                "predicted_start",
                "predicted_end",
            ] {
                assert_eq!(found[0][field], slot[field], "{id} {field}");
            }
        }
    }
    let starts = items(&flow)
        .iter()
        .filter(|i| i["kind"] != "warm_up" && i["kind"] != "entry")
        .count();
    assert_eq!(starts, expected);
    for block in flow["blocks"].as_array().unwrap() {
        let entry = prediction["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["id"] == block["id"])
            .unwrap();
        for field in [
            "status",
            "planned_start",
            "planned_end",
            "predicted_start",
            "ended_at",
        ] {
            assert_eq!(block[field], entry[field], "block {} {field}", block["id"]);
        }
    }
    let listed: usize = flow["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["never_called"].as_array().unwrap().len())
        .sum();
    assert_eq!(listed, never_called);
    for (index, warmup) in items(&flow).iter().enumerate() {
        if warmup["kind"] == "warm_up" {
            let first = &items(&flow)[index + 1];
            assert_eq!(first["block_id"], warmup["block_id"]);
            assert_eq!(warmup["planned_end"], first["planned_start"]);
        }
    }
    flow
}

/// Interleaved categories, a block without a warm-up, a skipped heat whose
/// acts start in the final, finalist slots, a rerun and a late act.
#[tokio::test]
async fn finals_skipped_heats_reruns_and_late_acts_match_the_prediction() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let admin = app.create_admin().await;
    let (owner, club_id) = app.create_club_owner("Owner", "RSV").await;
    let anna = single(&app, &owner, club_id, "Anna", "2015").await;
    let berta = single(&app, &owner, club_id, "Berta", "2015").await;
    let carla = single(&app, &owner, club_id, "Carla", "2018").await;
    let dora = single(&app, &owner, club_id, "Dora", "2011").await;
    for entry in get(&app, "/api/query/list_timeplan", None)
        .await
        .as_array()
        .unwrap()
    {
        let body = json!({ "id": entry["id"] });
        command(&app, &admin, "delete_timeplan_entry", body).await;
    }
    let final_id = app.final_id("Finale EW").await;
    for entry in [
        json!({ "category": "EWU13", "earliest_start_time": START }),
        json!({ "category": "EWU11" }),
        json!({ "category": "EWU17" }),
        json!({ "final_id": final_id }),
    ] {
        command(&app, &admin, "add_timeplan_entry", entry).await;
    }
    let heat = app.heat_id("E EW").await;
    command(
        &app,
        &admin,
        "set_heat_skip",
        json!({ "id": heat, "skip": true }),
    )
    .await;
    let blocks: Vec<Value> = get(&app, "/api/query/list_timeplan", None)
        .await
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].clone())
        .collect();
    command(
        &app,
        &admin,
        "set_block_order",
        json!({ "timeplan_id": blocks[0], "slots": [
            { "Act": { "act_id": anna } },
            { "Act": { "act_id": carla } },
            { "Act": { "act_id": berta } },
        ] }),
    )
    .await;

    let flow = assert_matches_prediction(&app, &admin).await;
    let acts: Vec<&Value> = items(&flow).iter().filter(|i| i["kind"] == "act").collect();
    assert_eq!(acts[1]["act_id"], json!(carla));
    assert_ne!(acts[0]["category_id"], acts[1]["category_id"]);
    // The skipped heat's act rides in the final.
    let direct = acts.iter().find(|i| i["act_id"] == json!(dora)).unwrap();
    assert_eq!(direct["final_id"], json!(final_id));
    assert!(items(&flow).iter().any(|i| i["kind"] == "finalist"));

    let warmup = |block: &Value, seconds: Option<i64>| json!({ "timeplan_id": block, "einfahrzeit_seconds": seconds });
    // Without an own warm-up the final shares the one of the empty block
    // before it.
    command(
        &app,
        &admin,
        "set_block_warmup",
        warmup(&blocks[3], Some(0)),
    )
    .await;
    let flow = assert_matches_prediction(&app, &admin).await;
    let shared = format!("warmup:{}", blocks[3]);
    assert!(items(&flow).iter().any(|i| i["id"] == shared));
    // The first block has nothing to share: no warm-up.
    command(
        &app,
        &admin,
        "set_block_warmup",
        warmup(&blocks[0], Some(0)),
    )
    .await;
    let flow = assert_matches_prediction(&app, &admin).await;
    assert_eq!(items(&flow)[0]["kind"], "act");
    command(&app, &admin, "set_block_warmup", warmup(&blocks[0], None)).await;

    // Warm-up, Anna, judging, Carla: Anna can ride again.
    for _ in 0..4 {
        command(&app, &admin, "timeplan_forward", json!(null)).await;
    }
    command(
        &app,
        &admin,
        "schedule_rerun",
        json!({ "timeplan_id": blocks[0], "start": { "Act": { "act_id": anna } } }),
    )
    .await;
    let flow = assert_matches_prediction(&app, &admin).await;
    assert!(items(&flow).iter().any(|i| i["rerun"] == true));

    // Past the first block, then a late act of its category.
    for _ in 0..6 {
        command(&app, &admin, "timeplan_forward", json!(null)).await;
    }
    single(&app, &owner, club_id, "Emma", "2015").await;
    let flow = assert_matches_prediction(&app, &admin).await;
    assert_eq!(flow["blocks"][0]["status"], "Ended");
    // Named by its act, as a single's act has no title.
    assert!(flow["blocks"][0]["never_called"][0]["act_id"].is_string());
    assert_eq!(
        flow["blocks"][0]["never_called"].as_array().unwrap().len(),
        1
    );
}
