//! Reserve judges and absences (#497, ADR 0029): reserve seats per task and
//! Durchgang, numbered apart from the regular seats, and an absent flag per
//! assignment.

mod common;

use axum::http::StatusCode;
use common::TestApp;
use einrad_server::ids::{CategoryId, ClubId};
use serde_json::{Value, json};
use sqlx::SqlitePool;

const BEFORE: i64 = 20261130120000;

const HEAT: &str = "x'aa000000000000000000000000000001'";
const SESSION: &str = "x'0190f2d4b1c07abc8def0123456789a1'";

async fn exec(db: &SqlitePool, sql: &str) {
    sqlx::query(sqlx::AssertSqlSafe(sql.to_string()))
        .execute(db)
        .await
        .unwrap_or_else(|e| panic!("{sql}: {e}"));
}

async fn count(db: &SqlitePool, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(db).await.unwrap()
}

/// A database just before the reserve migration: one heat with one session
/// and three judges (Max Müller, Erika Mustermann, Anna Beispiel).
async fn before() -> (SqlitePool, sqlx::migrate::Migrator) {
    let db = common::in_memory().await;
    let migrator = sqlx::migrate!("./migrations");
    migrator.run_to(BEFORE, &db).await.unwrap();
    for sql in [
        format!("INSERT INTO heats (id, name, code) VALUES ({HEAT}, 'Einzel EM', 'E EM')"),
        "INSERT INTO users (id, email, email_verified, name, password) VALUES (x'11', 'owner@example.com', TRUE, 'Owner', 'x')".to_string(),
        "INSERT INTO clubs (id, name, owner_id) VALUES (x'10', 'RSV', x'11')".to_string(),
        "INSERT INTO judge (id, club_id, firstname, lastname, birthdate, is_trained) VALUES \
         (x'20', x'10', 'Max', 'Müller', '1990-01-01T00:00:00Z', TRUE), \
         (x'21', x'10', 'Erika', 'Mustermann', '1991-01-01T00:00:00Z', TRUE), \
         (x'22', x'10', 'Anna', 'Beispiel', '1992-01-01T00:00:00Z', TRUE)"
            .to_string(),
        format!("INSERT INTO jury_sessions (id, heat_id) VALUES ({SESSION}, {HEAT})"),
        format!(
            "INSERT INTO jury_assignments (judge_id, heat_id, session_id, task, seat) \
             VALUES (x'20', {HEAT}, {SESSION}, 'technical', 1), (x'21', {HEAT}, {SESSION}, 'technical', 2)"
        ),
    ] {
        exec(&db, &sql).await;
    }
    (db, migrator)
}

#[tokio::test]
async fn the_migration_defaults_the_reserves_to_one_and_adds_no_reserve_assignments() {
    let (db, migrator) = before().await;
    migrator.run(&db).await.unwrap();

    let heat: (i64, i64, i64) = sqlx::query_as(
        "SELECT jury_reserve_technical, jury_reserve_performance, jury_reserve_dismounts FROM heats",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(heat, (1, 1, 1));
    let session: (Option<i64>, Option<i64>, Option<i64>) = sqlx::query_as(
        "SELECT reserve_technical, reserve_performance, reserve_dismounts FROM jury_sessions",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(session, (None, None, None));
    assert_eq!(count(&db, "SELECT COUNT(*) FROM jury_assignments").await, 2);
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM jury_assignments WHERE reserve OR absent"
        )
        .await,
        0
    );
}

#[tokio::test]
async fn the_down_migration_deletes_reserve_and_absent_rows_and_keeps_the_regular_ones() {
    let (db, migrator) = before().await;
    migrator.run(&db).await.unwrap();
    exec(
        &db,
        &format!(
            "INSERT INTO jury_assignments (judge_id, heat_id, session_id, task, seat, reserve) \
             VALUES (x'22', {HEAT}, {SESSION}, 'technical', 1, TRUE)"
        ),
    )
    .await;
    exec(
        &db,
        "UPDATE jury_assignments SET absent = TRUE WHERE judge_id = x'21'",
    )
    .await;

    migrator.undo(&db, BEFORE).await.unwrap();

    assert_eq!(count(&db, "SELECT COUNT(*) FROM jury_assignments").await, 1);
    let columns: Vec<String> =
        sqlx::query_scalar("SELECT name FROM pragma_table_info('jury_assignments')")
            .fetch_all(&db)
            .await
            .unwrap();
    assert!(!columns.contains(&"reserve".to_string()), "{columns:?}");
    assert!(!columns.contains(&"absent".to_string()), "{columns:?}");
    // The old rules are back: a judge once per session, a seat once.
    assert!(
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO jury_assignments (judge_id, heat_id, session_id, task, seat) \
             VALUES (x'20', {HEAT}, {SESSION}, 'performance', 1)"
        )))
        .execute(&db)
        .await
        .is_err()
    );

    migrator.run(&db).await.unwrap();
    assert_eq!(count(&db, "SELECT COUNT(*) FROM jury_assignments").await, 1);
}

async fn unit_named(app: &TestApp, cookie: &str, name: &str) -> Value {
    let response = app.get("/api/query/list_jury_units", Some(cookie)).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    response
        .body
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["name"] == name)
        .unwrap_or_else(|| panic!("no unit {name}"))
        .clone()
}

async fn plan(app: &TestApp, admin: &str) -> Vec<Value> {
    let response = app.get("/api/query/list_jury_plan", Some(admin)).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    response.body["assignments"].as_array().unwrap().clone()
}

fn message(response: &common::TestResponse) -> String {
    response.body["message"]
        .as_str()
        .unwrap()
        .trim_matches('"')
        .to_string()
}

/// A heat "Neu" (EMU17, EMU23) with T3, P2, A2 needed and the default one
/// reserve per task, an admin and a club.
struct Fixture {
    app: TestApp,
    admin: String,
    unit: Value,
    session: Value,
    club: (String, ClubId),
}

impl Fixture {
    async fn new() -> Self {
        let app = TestApp::new(common::in_memory_migrated().await).await;
        let admin = app.create_admin().await;
        let club = app.create_club_owner("Owner RSV", "RSV").await;
        let mut ids: Vec<CategoryId> = vec![];
        for category in ["EMU17", "EMU23"] {
            ids.push(app.category_id(category).await);
        }
        let response = app
            .post(
                "/api/command/add_heat",
                json!({ "name": "Neu", "description": null, "category_ids": ids }),
                Some(&admin),
            )
            .await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        let unit = unit_named(&app, &admin, "Neu").await;
        let session = unit["sessions"][0]["id"].clone();
        let f = Fixture {
            app,
            admin,
            unit,
            session,
            club,
        };
        let response = f.edit_unit(json!({})).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        f
    }

    async fn reload_unit(&mut self) {
        self.unit = unit_named(&self.app, &self.admin, "Neu").await;
    }

    /// Saves the unit with T3, P2, A2 and the given extra fields (reserve
    /// counts).
    async fn edit_unit(&self, extra: Value) -> common::TestResponse {
        let mut body = json!({
            "kind": self.unit["kind"], "id": self.unit["id"], "registrable": true,
            "deployments": 2, "needed_technical": 3, "needed_performance": 2,
            "needed_dismounts": 2,
        });
        for (key, value) in extra.as_object().unwrap() {
            body[key] = value.clone();
        }
        self.app
            .post("/api/command/edit_jury_unit", body, Some(&self.admin))
            .await
    }

    async fn edit_session(&self, extra: Value) -> common::TestResponse {
        let mut body = json!({ "id": self.session });
        for (key, value) in extra.as_object().unwrap() {
            body[key] = value.clone();
        }
        self.app
            .post("/api/command/edit_jury_session", body, Some(&self.admin))
            .await
    }

    async fn judge(&self, first: &str, last: &str, trained: bool) -> Value {
        let response = self
            .app
            .post(
                "/api/command/add_club_judge",
                json!({
                    "club_id": self.club.1, "firstname": first, "lastname": last,
                    "birthdate": "1997-01-01T00:00:00.000Z", "is_trained": trained,
                    "max_deployments": null, "note": null, "registrations": [],
                }),
                Some(&self.club.0),
            )
            .await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        response.body["judge_id"].clone()
    }

    async fn assign(
        &self,
        judge: &Value,
        task: &str,
        seat: Option<i64>,
        reserve: bool,
    ) -> common::TestResponse {
        let mut body = json!({
            "judge_id": judge, "session_id": self.session, "task": task, "reserve": reserve,
        });
        if let Some(seat) = seat {
            body["seat"] = json!(seat);
        }
        self.app
            .post("/api/command/assign_judge", body, Some(&self.admin))
            .await
    }

    async fn assign_ok(&self, judge: &Value, task: &str, seat: Option<i64>, reserve: bool) {
        let response = self.assign(judge, task, seat, reserve).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    }

    async fn seat_judge(
        &self,
        judge: &Value,
        task: &str,
        seat: i64,
        reserve: bool,
    ) -> common::TestResponse {
        self.app
            .post(
                "/api/command/seat_judge",
                json!({
                    "judge_id": judge, "session_id": self.session, "task": task,
                    "seat": seat, "reserve": reserve,
                }),
                Some(&self.admin),
            )
            .await
    }

    async fn unassign(&self, judge: &Value) {
        let response = self
            .app
            .post(
                "/api/command/unassign_judge",
                json!({ "judge_id": judge, "session_id": self.session }),
                Some(&self.admin),
            )
            .await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    }

    /// The assignment of `judge` that is not absent, from the jury lead's plan.
    async fn active(&self, judge: &Value) -> Option<Value> {
        plan(&self.app, &self.admin)
            .await
            .into_iter()
            .find(|a| &a["judge_id"] == judge && a["absent"] == false)
    }

    /// Every row of `judge` in the jury lead's plan, absent ones included.
    async fn rows_of(&self, judge: &Value) -> Vec<Value> {
        plan(&self.app, &self.admin)
            .await
            .into_iter()
            .filter(|a| &a["judge_id"] == judge)
            .collect()
    }

    async fn set_absent(&self, assignment: &Value, absent: bool) -> common::TestResponse {
        self.app
            .post(
                "/api/command/set_assignment_absent",
                json!({ "assignment_id": assignment, "absent": absent }),
                Some(&self.admin),
            )
            .await
    }

    async fn substitute(
        &self,
        task: &str,
        seat: i64,
        reserve_judge: Option<&Value>,
    ) -> common::TestResponse {
        self.app
            .post(
                "/api/command/substitute_reserve",
                json!({
                    "session_id": self.session, "task": task, "seat": seat,
                    "reserve_judge_id": reserve_judge,
                }),
                Some(&self.admin),
            )
            .await
    }

    /// The seat label and reserve flag of `judge`'s active row.
    async fn seat_of(&self, judge: &Value) -> Option<(String, bool)> {
        self.active(judge).await.map(|a| {
            (
                a["seat_label"].as_str().unwrap().to_string(),
                a["reserve"].as_bool().unwrap(),
            )
        })
    }
}

const REFUSED: StatusCode = StatusCode::INTERNAL_SERVER_ERROR;

#[tokio::test]
async fn a_unit_and_its_durchgang_have_one_reserve_per_task_by_default() {
    let f = Fixture::new().await;
    for task in ["technical", "performance", "dismounts"] {
        assert_eq!(f.unit[format!("reserve_{task}")], 1);
        assert_eq!(f.unit["sessions"][0][format!("reserve_{task}")], 1);
        assert_eq!(
            f.unit["sessions"][0][format!("override_reserve_{task}")],
            Value::Null
        );
    }
}

#[tokio::test]
async fn the_unit_form_sets_the_reserve_counts_and_a_session_overrides_them() {
    let mut f = Fixture::new().await;
    let response = f
        .edit_unit(
            json!({ "reserve_technical": 2, "reserve_performance": 0, "reserve_dismounts": 1 }),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    f.reload_unit().await;
    assert_eq!(f.unit["reserve_technical"], 2);
    assert_eq!(f.unit["reserve_performance"], 0);
    assert_eq!(f.unit["sessions"][0]["reserve_technical"], 2);

    let response = f.edit_session(json!({ "reserve_technical": 4 })).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    f.reload_unit().await;
    assert_eq!(f.unit["sessions"][0]["reserve_technical"], 4);
    assert_eq!(f.unit["sessions"][0]["override_reserve_technical"], 4);
    assert_eq!(f.unit["sessions"][0]["reserve_performance"], 0);

    // A unit saved without reserve fields keeps its counts.
    let response = f.edit_unit(json!({})).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    f.reload_unit().await;
    assert_eq!(f.unit["reserve_technical"], 2);
}

#[tokio::test]
async fn negative_reserve_counts_are_refused() {
    let f = Fixture::new().await;
    let response = f.edit_unit(json!({ "reserve_technical": -1 })).await;
    assert_eq!(response.status, REFUSED, "{:?}", response.body);
    let response = f.edit_session(json!({ "reserve_dismounts": -1 })).await;
    assert_eq!(response.status, REFUSED, "{:?}", response.body);
}

#[tokio::test]
async fn reserves_sit_on_reserve_seats_numbered_apart_from_the_regular_ones() {
    let f = Fixture::new().await;
    let max = f.judge("Max", "Müller", true).await;
    let erika = f.judge("Erika", "Mustermann", true).await;
    f.assign_ok(&max, "technical", None, false).await;
    f.assign_ok(&erika, "technical", None, true).await;

    assert_eq!(f.seat_of(&max).await, Some(("T1".to_string(), false)));
    assert_eq!(
        f.seat_of(&erika).await,
        Some(("Ersatz T1".to_string(), true))
    );
    let reserve = f.active(&erika).await.unwrap();
    assert_eq!(reserve["seat"], 1);
}

#[tokio::test]
async fn a_task_refuses_more_reserves_than_planned() {
    let f = Fixture::new().await;
    let max = f.judge("Max", "Müller", true).await;
    let erika = f.judge("Erika", "Mustermann", true).await;
    f.assign_ok(&max, "technical", None, true).await;
    let full = f.assign(&erika, "technical", None, true).await;
    assert_eq!(full.status, REFUSED, "{:?}", full.body);
    assert_eq!(
        message(&full),
        "Alle Ersatzplätze für Technik sind besetzt."
    );
    let beyond = f.assign(&erika, "technical", Some(2), true).await;
    assert_eq!(beyond.status, REFUSED, "{:?}", beyond.body);
    assert_eq!(
        message(&beyond),
        "Platz Ersatz T2 gibt es in diesem Durchgang nicht."
    );
    let taken = f.assign(&erika, "technical", Some(1), true).await;
    assert_eq!(taken.status, StatusCode::CONFLICT, "{:?}", taken.body);
}

#[tokio::test]
async fn zero_reserves_means_no_reserve_seats() {
    let f = Fixture::new().await;
    assert_eq!(
        f.edit_unit(json!({ "reserve_dismounts": 0 })).await.status,
        StatusCode::OK
    );
    let max = f.judge("Max", "Müller", false).await;
    let response = f.assign(&max, "dismounts", None, true).await;
    assert_eq!(response.status, REFUSED, "{:?}", response.body);
}

#[tokio::test]
async fn a_judge_sits_once_per_durchgang_regular_or_reserve() {
    let f = Fixture::new().await;
    let max = f.judge("Max", "Müller", true).await;
    f.assign_ok(&max, "technical", None, false).await;
    let response = f.assign(&max, "performance", None, true).await;
    assert_eq!(response.status, REFUSED, "{:?}", response.body);
    assert_eq!(message(&response), "Die JurorIn ist hier schon eingeteilt.");
}

#[tokio::test]
async fn an_untrained_judge_can_only_be_a_dismount_reserve() {
    let f = Fixture::new().await;
    let max = f.judge("Max", "Müller", false).await;
    let response = f.assign(&max, "technical", None, true).await;
    assert_eq!(response.status, REFUSED, "{:?}", response.body);
    f.assign_ok(&max, "dismounts", None, true).await;
}

#[tokio::test]
async fn lowering_the_reserve_count_is_refused_while_a_seat_above_it_is_occupied() {
    let mut f = Fixture::new().await;
    f.edit_unit(json!({ "reserve_technical": 3 })).await;
    let max = f.judge("Max", "Müller", true).await;
    f.assign_ok(&max, "technical", Some(3), true).await;

    let response = f.edit_unit(json!({ "reserve_technical": 2 })).await;
    assert_eq!(response.status, StatusCode::CONFLICT, "{:?}", response.body);
    assert!(
        message(&response).contains("Ersatz T3"),
        "{}",
        message(&response)
    );
    f.reload_unit().await;
    assert_eq!(f.unit["reserve_technical"], 3);

    // A session override is checked the same way.
    let response = f.edit_session(json!({ "reserve_technical": 1 })).await;
    assert_eq!(response.status, StatusCode::CONFLICT, "{:?}", response.body);

    // Free seat 3, and lowering works.
    f.unassign(&max).await;
    let response = f.edit_unit(json!({ "reserve_technical": 2 })).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
}

#[tokio::test]
async fn an_absent_row_stays_as_history_and_frees_its_seat_and_its_judge() {
    let f = Fixture::new().await;
    let max = f.judge("Max", "Müller", true).await;
    f.assign_ok(&max, "technical", Some(2), false).await;
    let row = f.active(&max).await.unwrap();

    let response = f.set_absent(&row["id"], true).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);

    // The jury lead still sees the row, flagged.
    let rows = f.rows_of(&max).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["absent"], true);
    assert_eq!(rows[0]["seat_label"], "T2");
    // Another judge takes the seat, and the absent judge can be assigned again.
    let erika = f.judge("Erika", "Mustermann", true).await;
    f.assign_ok(&erika, "technical", Some(2), false).await;
    f.assign_ok(&max, "performance", None, false).await;
    assert_eq!(f.rows_of(&max).await.len(), 2);
    // Marking again is harmless.
    let again = f.set_absent(&row["id"], true).await;
    assert_eq!(again.status, StatusCode::OK, "{:?}", again.body);
}

#[tokio::test]
async fn any_assignment_can_be_marked_absent_reserves_included() {
    let f = Fixture::new().await;
    let max = f.judge("Max", "Müller", true).await;
    f.assign_ok(&max, "technical", None, true).await;
    let row = f.active(&max).await.unwrap();
    assert_eq!(f.set_absent(&row["id"], true).await.status, StatusCode::OK);
    assert_eq!(f.active(&max).await, None);
    // The reserve seat is free again.
    let erika = f.judge("Erika", "Mustermann", true).await;
    f.assign_ok(&erika, "technical", None, true).await;
    // An unknown assignment is a 404.
    let unknown = f
        .set_absent(&json!("01900000-0000-7000-8000-000000000000"), true)
        .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND, "{:?}", unknown.body);
}

#[tokio::test]
async fn un_absenting_is_refused_when_the_seat_is_taken_or_the_judge_sits_elsewhere() {
    let f = Fixture::new().await;
    let max = f.judge("Max", "Müller", true).await;
    let erika = f.judge("Erika", "Mustermann", true).await;
    f.assign_ok(&max, "technical", Some(1), false).await;
    let row = f.active(&max).await.unwrap();
    f.set_absent(&row["id"], true).await;
    f.assign_ok(&erika, "technical", Some(1), false).await;

    let taken = f.set_absent(&row["id"], false).await;
    assert_eq!(taken.status, StatusCode::CONFLICT, "{:?}", taken.body);

    f.unassign(&erika).await;
    f.assign_ok(&max, "performance", None, false).await;
    let elsewhere = f.set_absent(&row["id"], false).await;
    assert_eq!(
        elsewhere.status,
        StatusCode::CONFLICT,
        "{:?}",
        elsewhere.body
    );

    f.unassign(&max).await;
    let ok = f.set_absent(&row["id"], false).await;
    assert_eq!(ok.status, StatusCode::OK, "{:?}", ok.body);
    assert_eq!(f.seat_of(&max).await, Some(("T1".to_string(), false)));
}

#[tokio::test]
async fn unassigning_removes_the_active_row_and_keeps_the_absent_history() {
    let f = Fixture::new().await;
    let max = f.judge("Max", "Müller", true).await;
    f.assign_ok(&max, "technical", Some(1), false).await;
    let row = f.active(&max).await.unwrap();
    f.set_absent(&row["id"], true).await;
    f.assign_ok(&max, "performance", None, false).await;
    f.unassign(&max).await;
    let rows = f.rows_of(&max).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["absent"], true);
}

#[tokio::test]
async fn substituting_moves_the_reserve_into_the_absent_judges_seat_in_one_step() {
    let f = Fixture::new().await;
    let max = f.judge("Max", "Müller", true).await;
    let erika = f.judge("Erika", "Mustermann", true).await;
    f.assign_ok(&max, "technical", Some(2), false).await;
    f.assign_ok(&erika, "technical", None, true).await;

    let response = f.substitute("technical", 2, None).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);

    assert_eq!(f.seat_of(&erika).await, Some(("T2".to_string(), false)));
    assert_eq!(f.active(&max).await, None);
    let rows = f.rows_of(&max).await;
    assert_eq!(rows[0]["absent"], true);
    assert_eq!(rows[0]["seat_label"], "T2");
    // The reserve seat is free again.
    let anna = f.judge("Anna", "Beispiel", true).await;
    f.assign_ok(&anna, "technical", None, true).await;
}

#[tokio::test]
async fn substituting_can_name_the_reserve_and_one_of_another_task_may_take_the_seat() {
    let f = Fixture::new().await;
    let max = f.judge("Max", "Müller", true).await;
    let erika = f.judge("Erika", "Mustermann", true).await;
    f.assign_ok(&max, "technical", Some(1), false).await;
    f.assign_ok(&erika, "performance", None, true).await;

    let response = f.substitute("technical", 1, Some(&erika)).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert_eq!(f.seat_of(&erika).await, Some(("T1".to_string(), false)));
}

#[tokio::test]
async fn substituting_without_a_reserve_or_an_occupied_seat_changes_nothing() {
    let f = Fixture::new().await;
    let max = f.judge("Max", "Müller", true).await;
    f.assign_ok(&max, "technical", Some(1), false).await;
    let before = plan(&f.app, &f.admin).await;

    let no_reserve = f.substitute("technical", 1, None).await;
    assert_eq!(no_reserve.status, REFUSED, "{:?}", no_reserve.body);
    let empty_seat = f.substitute("technical", 3, None).await;
    assert_eq!(empty_seat.status, REFUSED, "{:?}", empty_seat.body);
    assert_eq!(plan(&f.app, &f.admin).await, before);

    // An untrained reserve can't take a technical seat.
    let erika = f.judge("Erika", "Mustermann", false).await;
    f.assign_ok(&erika, "dismounts", None, true).await;
    let untrained = f.substitute("technical", 1, Some(&erika)).await;
    assert_eq!(untrained.status, REFUSED, "{:?}", untrained.body);
    assert_eq!(plan(&f.app, &f.admin).await.len(), 2);
    assert_eq!(f.active(&max).await.unwrap()["absent"], false);
}

#[tokio::test]
async fn a_regular_judge_cannot_be_named_as_the_reserve() {
    let f = Fixture::new().await;
    let max = f.judge("Max", "Müller", true).await;
    let erika = f.judge("Erika", "Mustermann", true).await;
    f.assign_ok(&max, "technical", Some(1), false).await;
    f.assign_ok(&erika, "technical", Some(2), false).await;
    let response = f.substitute("technical", 1, Some(&erika)).await;
    assert_eq!(response.status, REFUSED, "{:?}", response.body);
}

#[tokio::test]
async fn seat_judge_moves_a_judge_between_regular_and_reserve_seats() {
    let f = Fixture::new().await;
    let max = f.judge("Max", "Müller", true).await;
    let erika = f.judge("Erika", "Mustermann", true).await;
    f.assign_ok(&max, "technical", Some(1), false).await;
    f.assign_ok(&erika, "technical", Some(1), true).await;

    // Swap: Max takes the reserve seat, Erika his regular one.
    let response = f.seat_judge(&max, "technical", 1, true).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert_eq!(response.body["outcome"], "swapped");
    assert_eq!(f.seat_of(&max).await, Some(("Ersatz T1".to_string(), true)));
    assert_eq!(f.seat_of(&erika).await, Some(("T1".to_string(), false)));

    // Move to a free regular seat.
    let response = f.seat_judge(&max, "technical", 3, false).await;
    assert_eq!(response.body["outcome"], "moved");
    assert_eq!(f.seat_of(&max).await, Some(("T3".to_string(), false)));
    // A reserve seat beyond the count can't be chosen.
    let response = f.seat_judge(&max, "technical", 2, true).await;
    assert_eq!(response.status, REFUSED, "{:?}", response.body);
}

#[tokio::test]
async fn an_absent_row_is_ignored_when_seating_a_judge() {
    let f = Fixture::new().await;
    let max = f.judge("Max", "Müller", true).await;
    let erika = f.judge("Erika", "Mustermann", true).await;
    f.assign_ok(&max, "technical", Some(1), false).await;
    let row = f.active(&max).await.unwrap();
    f.set_absent(&row["id"], true).await;
    // Seating Erika on the absent judge's seat is a plain assignment.
    let response = f.seat_judge(&erika, "technical", 1, false).await;
    assert_eq!(response.body["outcome"], "assigned", "{:?}", response.body);
    // Seating the absent judge again does not touch the history row.
    let response = f.seat_judge(&max, "technical", 2, false).await;
    assert_eq!(response.body["outcome"], "assigned", "{:?}", response.body);
    assert_eq!(f.rows_of(&max).await.len(), 2);
}

#[tokio::test]
async fn the_published_plan_leaves_out_absent_judges_and_lists_reserves() {
    let f = Fixture::new().await;
    let max = f.judge("Max", "Müller", true).await;
    let erika = f.judge("Erika", "Mustermann", true).await;
    f.assign_ok(&max, "technical", Some(1), false).await;
    f.assign_ok(&erika, "technical", None, true).await;
    let row = f.active(&max).await.unwrap();
    f.set_absent(&row["id"], true).await;
    f.app.close_registration().await;
    let published = f
        .app
        .post(
            "/api/command/set_jury_plan_published",
            json!({ "published": true }),
            Some(&f.admin),
        )
        .await;
    assert_eq!(published.status, StatusCode::OK, "{:?}", published.body);

    // Public and club views: only the reserve, flagged.
    let public = f.app.get("/api/query/juryplan", None).await;
    let entries = public.body["assignments"].as_array().unwrap();
    assert_eq!(entries.len(), 1, "{:?}", public.body);
    assert_eq!(entries[0]["assignment"]["reserve"], true);
    assert_eq!(entries[0]["judge_name"], "Erika Mustermann");
    let own = f
        .app
        .get(
            &format!("/api/query/list_jury_plan?club_id={}", f.club.1),
            Some(&f.club.0),
        )
        .await;
    assert_eq!(own.body["assignments"].as_array().unwrap().len(), 1);
    // The jury lead's plan keeps the history.
    assert_eq!(plan(&f.app, &f.admin).await.len(), 2);
    // The public sessions carry the reserve counts.
    assert_eq!(public.body["sessions"][0]["reserve_technical"], 1);
}

#[tokio::test]
async fn merging_keeps_a_reserve_on_a_reserve_seat_and_drops_the_absence_history() {
    let mut f = Fixture::new().await;
    let categories: Vec<Value> = f.unit["sessions"][0]["categories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].clone())
        .collect();
    let split = f
        .app
        .post(
            "/api/command/set_jury_sessions",
            json!({
                "kind": f.unit["kind"], "id": f.unit["id"],
                "sessions": [
                    { "id": f.session, "category_ids": [categories[0]] },
                    { "category_ids": [categories[1]] },
                ],
                "keep_assignments": [],
                "delete_assignments": [],
            }),
            Some(&f.admin),
        )
        .await;
    assert_eq!(split.status, StatusCode::OK, "{:?}", split.body);
    f.reload_unit().await;
    let second = f.unit["sessions"][1]["id"].clone();
    let max = f.judge("Max", "Müller", true).await;
    let erika = f.judge("Erika", "Mustermann", true).await;
    for (judge, reserve) in [(&max, true), (&erika, false)] {
        let response = f
            .app
            .post(
                "/api/command/assign_judge",
                json!({
                    "judge_id": judge, "session_id": second, "task": "technical",
                    "reserve": reserve,
                }),
                Some(&f.admin),
            )
            .await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    }
    let rows = plan(&f.app, &f.admin).await;
    let reserve_row = rows.iter().find(|a| a["reserve"] == true).unwrap();
    let regular_row = rows.iter().find(|a| a["reserve"] == false).unwrap();
    assert_eq!(
        f.set_absent(&regular_row["id"], true).await.status,
        StatusCode::OK
    );

    let merged = f
        .app
        .post(
            "/api/command/set_jury_sessions",
            json!({
                "kind": f.unit["kind"], "id": f.unit["id"],
                "sessions": [{ "id": f.session, "category_ids": categories }],
                "keep_assignments": [{ "id": reserve_row["id"], "task": "technical", "reserve": true, "seat": 1 }],
                "delete_assignments": [{ "id": regular_row["id"], "absent": true }],
            }),
            Some(&f.admin),
        )
        .await;
    assert_eq!(merged.status, StatusCode::OK, "{:?}", merged.body);
    assert_eq!(merged.body["moved"], 1);
    assert_eq!(merged.body["deleted"], 1);
    assert_eq!(f.seat_of(&max).await, Some(("Ersatz T1".to_string(), true)));
    assert_eq!(plan(&f.app, &f.admin).await.len(), 1);
}
