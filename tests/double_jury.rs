//! Double jury (Doppeljury, #477, ADR 0027): linked Jury sessions share one
//! table and one set of seat numbers.

mod common;

use axum::http::StatusCode;
use common::{TestApp, TestResponse};
use serde_json::{Value, json};

struct Setup {
    app: TestApp,
    admin: String,
    /// JE EW, split into EWU11, EWU13 and EWU15 (needs 5 T, 5 P, 3 A each).
    split: [Value; 3],
    /// E EW's only session, same day.
    other: Value,
}

async fn post(app: &TestApp, admin: &str, command: &str, body: Value) -> TestResponse {
    app.post(&format!("/api/command/{command}"), body, Some(admin))
        .await
}

async fn ok(app: &TestApp, admin: &str, command: &str, body: Value) -> Value {
    let response = post(app, admin, command, body).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    response.body
}

async fn get(app: &TestApp, admin: &str, query: &str) -> Value {
    let response = app.get(&format!("/api/query/{query}"), Some(admin)).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    response.body
}

async fn unit(app: &TestApp, admin: &str, name: &str) -> Value {
    get(app, admin, "list_jury_units")
        .await
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["name"] == name)
        .unwrap_or_else(|| panic!("no unit {name}"))
        .clone()
}

/// The session as `list_jury_units` shows it now.
async fn session(app: &TestApp, admin: &str, id: &Value) -> Value {
    get(app, admin, "list_jury_units")
        .await
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|u| u["sessions"].as_array().unwrap().clone())
        .find(|s| &s["id"] == id)
        .unwrap_or_else(|| panic!("no session {id}"))
}

/// (position, T, P, A offsets), `None` outside a link.
async fn offsets(app: &TestApp, admin: &str, id: &Value) -> Option<[i64; 4]> {
    let link = session(app, admin, id).await["double_jury"].clone();
    (!link.is_null()).then(|| {
        [
            "position",
            "offset_technical",
            "offset_performance",
            "offset_dismounts",
        ]
        .map(|key| link[key].as_i64().unwrap())
    })
}

async fn setup() -> Setup {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    let je = unit(&app, &admin, "JE EW").await;
    let first = je["sessions"][0]["id"].clone();
    let mut categories = vec![];
    for name in ["EWU11", "EWU13", "EWU15"] {
        categories.push(app.category_id(name).await);
    }
    ok(
        &app,
        &admin,
        "set_jury_sessions",
        json!({
            "kind": "heat", "id": je["id"],
            "sessions": [
                { "id": first, "category_ids": [categories[0]] },
                { "category_ids": [categories[1]] },
                { "category_ids": [categories[2]] },
            ],
            "keep_assignments": [],
            "delete_assignments": [],
        }),
    )
    .await;
    let je = unit(&app, &admin, "JE EW").await;
    let split = [0, 1, 2].map(|i| je["sessions"][i]["id"].clone());
    let other = unit(&app, &admin, "E EW").await["sessions"][0]["id"].clone();
    Setup {
        app,
        admin,
        split,
        other,
    }
}

fn members(sessions: &[&Value]) -> Value {
    sessions
        .iter()
        .map(|id| json!({ "session_id": id }))
        .collect()
}

async fn link(s: &Setup, sessions: &[&Value]) -> Value {
    let response = s
        .app
        .post(
            "/api/command/save_double_jury",
            json!({ "sessions": members(sessions) }),
            Some(&s.admin),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    response.body["id"].clone()
}

/// Refused with 400 or 409 and a message that contains `text`.
fn refused(response: &TestResponse, status: StatusCode, text: &str) {
    assert_eq!(response.status, status, "{:?}", response.body);
    assert!(
        response.body["message"].as_str().unwrap().contains(text),
        "{:?}",
        response.body
    );
}

async fn judge(s: &Setup, first: &str, last: &str) -> Value {
    let (cookie, club_id) = s
        .app
        .create_club_owner(
            &format!("Owner {first}{last}"),
            &format!("RSV {first}{last}"),
        )
        .await;
    ok(
        &s.app,
        &cookie,
        "add_club_judge",
        json!({
            "club_id": club_id, "firstname": first, "lastname": last,
            "birthdate": "1997-01-01T00:00:00.000Z", "is_trained": true,
            "max_deployments": null, "note": null, "registrations": [],
        }),
    )
    .await["judge_id"]
        .clone()
}

async fn assign(s: &Setup, judge: &Value, session: &Value, task: &str) -> TestResponse {
    post(
        &s.app,
        &s.admin,
        "assign_judge",
        json!({ "judge_id": judge, "session_id": session, "task": task }),
    )
    .await
}

/// The judge's assignment in the session, from the jury lead's plan.
async fn assignment(s: &Setup, judge: &Value, session: &Value) -> Value {
    get(&s.app, &s.admin, "list_jury_plan").await["assignments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| &a["judge_id"] == judge && &a["session_id"] == session)
        .unwrap_or_else(|| panic!("no assignment"))
        .clone()
}

const ONE_SESSION: &str = "in dieser Doppeljury schon";

#[tokio::test]
async fn creating_a_link_fills_the_offsets_from_the_order_and_shows_continued_seats() {
    let s = setup().await;
    let [a, b, c] = &s.split;
    let max = judge(&s, "Max", "Müller").await;
    assert_eq!(
        assign(&s, &max, b, "technical").await.status,
        StatusCode::OK
    );
    assert_eq!(assignment(&s, &max, b).await["seat_label"], "T1");
    assert_eq!(offsets(&s.app, &s.admin, a).await, None);

    let id = link(&s, &[a, b, c]).await;
    assert_eq!(offsets(&s.app, &s.admin, a).await, Some([1, 0, 0, 0]));
    assert_eq!(offsets(&s.app, &s.admin, b).await, Some([2, 5, 5, 3]));
    assert_eq!(offsets(&s.app, &s.admin, c).await, Some([3, 10, 10, 6]));
    assert_eq!(session(&s.app, &s.admin, b).await["double_jury"]["id"], id);
    assert_eq!(session(&s.app, &s.admin, b).await["day"], "2027-06-05");

    let entry = assignment(&s, &max, b).await;
    assert_eq!(entry["seat_label"], "T6");
    assert_eq!(entry["seat"], 1);

    // The published plan's query carries both too.
    let plan = get(&s.app, &s.admin, "juryplan").await;
    assert_eq!(plan["assignments"][0]["assignment"]["seat_label"], "T6");
    let listed = plan["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| &x["session_id"] == b)
        .unwrap();
    assert_eq!(listed["double_jury"]["id"], id);
    assert_eq!(listed["double_jury"]["offset_technical"], 5);
    let outside = plan["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["session_id"] == s.other)
        .unwrap();
    assert_eq!(outside["double_jury"], Value::Null);
}

#[tokio::test]
async fn editing_replaces_members_order_and_offsets() {
    let s = setup().await;
    let [a, b, c] = &s.split;
    let id = link(&s, &[a, b]).await;
    let saved = ok(
        &s.app,
        &s.admin,
        "save_double_jury",
        json!({ "id": id, "sessions": [
            { "session_id": b },
            { "session_id": a, "offset_technical": 8 },
            { "session_id": c, "offset_technical": 13, "offset_performance": 20 },
        ] }),
    )
    .await;
    assert_eq!(saved["id"], id);
    assert_eq!(offsets(&s.app, &s.admin, b).await, Some([1, 0, 0, 0]));
    assert_eq!(offsets(&s.app, &s.admin, a).await, Some([2, 8, 5, 3]));
    assert_eq!(offsets(&s.app, &s.admin, c).await, Some([3, 13, 20, 6]));

    let response = post(
        &s.app,
        &s.admin,
        "save_double_jury",
        json!({ "id": s.other, "sessions": members(&[a, b]) }),
    )
    .await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn dissolving_clears_offsets_and_keeps_assignments() {
    let s = setup().await;
    let [a, b, _] = &s.split;
    let id = link(&s, &[a, b]).await;
    let max = judge(&s, "Max", "Müller").await;
    assert_eq!(
        assign(&s, &max, b, "performance").await.status,
        StatusCode::OK
    );
    assert_eq!(assignment(&s, &max, b).await["seat_label"], "P6");

    let response = s
        .app
        .post(
            "/api/command/dissolve_double_jury",
            json!({ "id": id }),
            Some(&s.admin),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert_eq!(offsets(&s.app, &s.admin, a).await, None);
    assert_eq!(offsets(&s.app, &s.admin, b).await, None);
    let entry = assignment(&s, &max, b).await;
    assert_eq!(entry["seat_label"], "P1");
    assert_eq!(entry["seat"], 1);

    let response = post(
        &s.app,
        &s.admin,
        "dissolve_double_jury",
        json!({ "id": id }),
    )
    .await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_link_needs_two_distinct_free_sessions_of_one_day() {
    let s = setup().await;
    let [a, b, c] = &s.split;
    let save = |sessions: Value| {
        post(
            &s.app,
            &s.admin,
            "save_double_jury",
            json!({ "sessions": sessions }),
        )
    };
    let bad = StatusCode::BAD_REQUEST;
    refused(&save(members(&[a])).await, bad, "mindestens zwei");
    refused(&save(members(&[a, a])).await, bad, "doppelt");
    let response = save(members(&[a, &unit(&s.app, &s.admin, "E EW").await["id"]])).await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    refused(
        &save(json!([{ "session_id": a }, { "session_id": b, "offset_technical": -1 }])).await,
        bad,
        "negativ",
    );
    // The final is not in the timeplan, so it has no day.
    let final_session = unit(&s.app, &s.admin, "Finale EW").await["sessions"][0]["id"].clone();
    refused(&save(members(&[a, &final_session])).await, bad, "Tag");

    link(&s, &[a, b]).await;
    refused(
        &save(members(&[b, c])).await,
        StatusCode::CONFLICT,
        "anderen Doppeljury",
    );

    // Another day: E EW's category starts the next one.
    let e = s.app.category_id("EWU17").await;
    sqlx::query(
        "UPDATE timeplan SET earliest_start_time = '2027-06-06T09:00:00Z' WHERE category_id = ?",
    )
    .bind(e)
    .execute(&s.app.db)
    .await
    .unwrap();
    refused(&save(members(&[c, &s.other])).await, bad, "Tag");
}

#[tokio::test]
async fn overlapping_seat_numbers_are_refused() {
    let s = setup().await;
    let [a, b, _] = &s.split;
    let conflict = StatusCode::CONFLICT;
    let response = post(
        &s.app,
        &s.admin,
        "save_double_jury",
        json!({ "sessions": [{ "session_id": a }, { "session_id": b, "offset_dismounts": 2 }] }),
    )
    .await;
    refused(&response, conflict, "Abstiege");
    assert_eq!(offsets(&s.app, &s.admin, a).await, None);

    link(&s, &[a, b]).await;
    // A needed count of the first session grows into the second.
    let response = post(
        &s.app,
        &s.admin,
        "edit_jury_session",
        json!({ "id": a, "needed_technical": 6 }),
    )
    .await;
    refused(&response, conflict, "Technik");
    assert_eq!(session(&s.app, &s.admin, a).await["needed_technical"], 5);
    // So does an inherited one.
    let je = unit(&s.app, &s.admin, "JE EW").await;
    let response = post(
        &s.app,
        &s.admin,
        "edit_jury_unit",
        json!({
            "kind": "heat", "id": je["id"], "registrable": true, "deployments": 2,
            "needed_technical": 5, "needed_performance": 6, "needed_dismounts": 3,
        }),
    )
    .await;
    refused(&response, conflict, "Performance");
    // Shrinking leaves a gap, which is fine.
    ok(
        &s.app,
        &s.admin,
        "edit_jury_session",
        json!({ "id": a, "needed_technical": 4 }),
    )
    .await;
}

#[tokio::test]
async fn an_overlap_in_another_link_blocks_no_edit() {
    let s = setup().await;
    let [a, b, _] = &s.split;
    link(&s, &[a, b]).await;
    // No command leaves an overlap behind, so force one.
    sqlx::query("UPDATE double_jury_sessions SET offset_technical = 0")
        .execute(&s.app.db)
        .await
        .unwrap();
    ok(
        &s.app,
        &s.admin,
        "edit_jury_session",
        json!({ "id": s.other, "needed_technical": 6 }),
    )
    .await;
    let response = post(
        &s.app,
        &s.admin,
        "edit_jury_session",
        json!({ "id": a, "needed_technical": 6 }),
    )
    .await;
    refused(&response, StatusCode::CONFLICT, "Technik");
}

#[tokio::test]
async fn a_judge_sits_in_one_session_of_a_link() {
    let s = setup().await;
    let [a, b, c] = &s.split;
    let max = judge(&s, "Max", "Müller").await;
    let erika = judge(&s, "Erika", "Mustermann").await;
    for session in [a, b] {
        assert_eq!(
            assign(&s, &max, session, "technical").await.status,
            StatusCode::OK
        );
    }
    // Linking sessions that already share a judge names them.
    let response = post(
        &s.app,
        &s.admin,
        "save_double_jury",
        json!({ "sessions": members(&[a, b]) }),
    )
    .await;
    refused(&response, StatusCode::CONFLICT, "Max Müller");

    link(&s, &[b, c]).await;
    let conflict = StatusCode::CONFLICT;
    refused(
        &assign(&s, &max, c, "performance").await,
        conflict,
        ONE_SESSION,
    );
    let response = post(
        &s.app,
        &s.admin,
        "seat_judge",
        json!({ "judge_id": max, "session_id": c, "task": "technical", "seat": 2 }),
    )
    .await;
    refused(&response, conflict, ONE_SESSION);

    // An absent judge is free for the other session, but then can't come back.
    let row = assignment(&s, &max, b).await["id"].clone();
    ok(
        &s.app,
        &s.admin,
        "set_assignment_absent",
        json!({ "assignment_id": row, "absent": true }),
    )
    .await;
    assert_eq!(
        assign(&s, &max, c, "technical").await.status,
        StatusCode::OK
    );
    let response = post(
        &s.app,
        &s.admin,
        "set_assignment_absent",
        json!({ "assignment_id": row, "absent": false }),
    )
    .await;
    refused(&response, conflict, ONE_SESSION);

    // A judge outside the link is unaffected.
    assert_eq!(
        assign(&s, &erika, a, "technical").await.status,
        StatusCode::OK
    );
    assert_eq!(
        assign(&s, &erika, &s.other, "technical").await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn refusals_name_the_displayed_seat() {
    let s = setup().await;
    let [a, b, _] = &s.split;
    link(&s, &[a, b]).await;
    let max = judge(&s, "Max", "Müller").await;
    assert_eq!(
        assign(&s, &max, b, "technical").await.status,
        StatusCode::OK
    );
    let erika = judge(&s, "Erika", "Mustermann").await;
    let response = post(
        &s.app,
        &s.admin,
        "assign_judge",
        json!({ "judge_id": erika, "session_id": b, "task": "technical", "seat": 1 }),
    )
    .await;
    refused(&response, StatusCode::CONFLICT, "Platz T6");
    let response = post(
        &s.app,
        &s.admin,
        "edit_jury_session",
        json!({ "id": b, "needed_technical": 0 }),
    )
    .await;
    refused(&response, StatusCode::CONFLICT, "Platz T6");
}

#[tokio::test]
async fn reserve_seats_take_no_offset_but_count_as_the_judges_seat() {
    let s = setup().await;
    let [a, b, _] = &s.split;
    link(&s, &[a, b]).await;
    let max = judge(&s, "Max", "Müller").await;
    let body = json!({ "judge_id": max, "session_id": b, "task": "technical", "reserve": true });
    ok(&s.app, &s.admin, "assign_judge", body).await;
    assert_eq!(assignment(&s, &max, b).await["seat_label"], "Ersatz T1");
    refused(
        &assign(&s, &max, a, "technical").await,
        StatusCode::CONFLICT,
        ONE_SESSION,
    );
    // More reserves than the offset leaves room for are no overlap.
    ok(
        &s.app,
        &s.admin,
        "edit_jury_session",
        json!({ "id": a, "reserve_technical": 9 }),
    )
    .await;
}

/// JE EW's sessions merged so that `keep` sessions remain (the first ones).
async fn merge(s: &Setup, keep: usize, kept_assignments: Value) -> TestResponse {
    let mut categories = vec![];
    for name in ["EWU11", "EWU13", "EWU15"] {
        categories.push(s.app.category_id(name).await);
    }
    let je = unit(&s.app, &s.admin, "JE EW").await;
    let sessions: Vec<Value> = (0..keep)
        .map(|i| {
            let own = if i + 1 == keep {
                &categories[i..]
            } else {
                &categories[i..=i]
            };
            json!({ "id": s.split[i], "category_ids": own })
        })
        .collect();
    post(
        &s.app,
        &s.admin,
        "set_jury_sessions",
        json!({
            "kind": "heat", "id": je["id"], "sessions": sessions,
            "keep_assignments": kept_assignments,
            "delete_assignments": [],
        }),
    )
    .await
}

#[tokio::test]
async fn merging_a_session_takes_it_out_and_a_link_of_one_is_dissolved() {
    let s = setup().await;
    let [a, b, c] = &s.split;
    link(&s, &[a, b, c]).await;
    assert_eq!(merge(&s, 2, json!([])).await.status, StatusCode::OK);
    assert_eq!(offsets(&s.app, &s.admin, a).await, Some([1, 0, 0, 0]));
    assert_eq!(offsets(&s.app, &s.admin, b).await, Some([2, 5, 5, 3]));

    assert_eq!(merge(&s, 1, json!([])).await.status, StatusCode::OK);
    assert_eq!(offsets(&s.app, &s.admin, a).await, None);
}

#[tokio::test]
async fn merging_refuses_a_move_that_puts_a_judge_twice_into_the_link() {
    let s = setup().await;
    let [a, b, c] = &s.split;
    let max = judge(&s, "Max", "Müller").await;
    for session in [a, c] {
        assert_eq!(
            assign(&s, &max, session, "technical").await.status,
            StatusCode::OK
        );
    }
    link(&s, &[a, &s.other]).await;
    // Max also sits in E EW's linked session once `a` is left.
    let row = assignment(&s, &max, a).await["id"].clone();
    ok(
        &s.app,
        &s.admin,
        "set_assignment_absent",
        json!({ "assignment_id": row, "absent": true }),
    )
    .await;
    assert_eq!(
        assign(&s, &max, &s.other, "technical").await.status,
        StatusCode::OK
    );
    // Merging everything into `a` would move Max's assignment of `c` there.
    let moved = assignment(&s, &max, c).await["id"].clone();
    refused(
        &merge(
            &s,
            1,
            json!([{ "id": moved, "task": "technical", "reserve": false, "seat": 1 }]),
        )
        .await,
        StatusCode::CONFLICT,
        ONE_SESSION,
    );
    assert_eq!(session(&s.app, &s.admin, b).await["number"], 2);
}

#[tokio::test]
async fn removing_a_unit_dissolves_a_link_of_two() {
    let s = setup().await;
    let [a, _, _] = &s.split;
    link(&s, &[a, &s.other]).await;
    let e = unit(&s.app, &s.admin, "E EW").await;
    // E EW feeds the final.
    let final_id = s.app.final_id("Finale EW").await;
    ok(&s.app, &s.admin, "delete_final", json!({ "id": final_id })).await;
    ok(&s.app, &s.admin, "delete_heat", json!({ "id": e["id"] })).await;
    assert_eq!(offsets(&s.app, &s.admin, a).await, None);
}

#[tokio::test]
async fn a_replace_drops_links() {
    let s = setup().await;
    let [a, b, _] = &s.split;
    link(&s, &[a, b]).await;
    let file = include_str!("fixtures/competition.toml").replacen(
        "fee_per_start = 15",
        "fee_per_start = 20",
        1,
    );
    let result = ok(
        &s.app,
        &s.admin,
        "import_competition",
        json!({ "file": file }),
    )
    .await;
    assert_eq!(result["outcome"], "replaced");
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM double_jury_sessions")
        .fetch_one(&s.app.db)
        .await
        .unwrap();
    assert_eq!(rows, 0);
}

#[tokio::test]
async fn only_the_jury_lead_manages_links() {
    let s = setup().await;
    let [a, b, _] = &s.split;
    let id = link(&s, &[a, b]).await;
    let (club, _) = s.app.create_club_owner("Owner", "RSV").await;
    for (command, body) in [
        ("save_double_jury", json!({ "sessions": members(&[a, b]) })),
        ("dissolve_double_jury", json!({ "id": id })),
    ] {
        let response = post(&s.app, &club, command, body).await;
        assert_eq!(response.status, StatusCode::FORBIDDEN, "{command}");
    }
}
