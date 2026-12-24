//! The rack in the hall pushes its public plan to production (ADR 0044). Every
//! test runs both servers: production on a real socket, the rack on a copy of
//! its database, as `make download` leaves it.

mod common;

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use axum::{
    body::Body,
    extract::Request,
    http::{Method, StatusCode},
    middleware::{self, Next},
    response::IntoResponse,
};
use common::{TempDir, TestApp, set_startlist_published, ws::Ws};
use einrad_server::{
    config::RackConfig,
    http_server::routes::get_api_openapi,
    ids::ActId,
    live::{Event as LiveEvent, Topic},
    player::ws::ACCESS_LOST,
    reloadable_sqlite,
};
use serde_json::{Value, json};

const TOKEN: &str = "test-rack-token";
const STARTLIST: &str = "/api/query/startlist";
const TIMEPLAN: &str = "/api/query/predict_timeplan?public=true";

fn url(path: &Path) -> String {
    format!("sqlite://{}", path.display())
}

/// Copies a database file the way `rsync` does: the file is replaced at once,
/// a server that has it open keeps the old one.
fn copy_database(from: &Path, to: &Path) {
    let part = to.with_extension("part");
    std::fs::copy(from, &part).unwrap();
    std::fs::rename(part, to).unwrap();
}

async fn server(file: &Path, rack: RackConfig) -> TestApp {
    let db = reloadable_sqlite::connect(&url(file)).await.unwrap();
    TestApp::with_rack(db, &url(file), rack).await
}

fn accepting() -> RackConfig {
    RackConfig {
        push_url: None,
        token: Some(TOKEN.into()),
    }
}

struct Event {
    dir: TempDir,
    production: TestApp,
    admin: String,
    address: std::net::SocketAddr,
    /// Cuts production off from the rack.
    offline: Arc<AtomicBool>,
    /// The bodies of the pushes production got.
    pushes: Arc<Mutex<Vec<String>>>,
    act: ActId,
    /// The act's name before anything changes.
    name: String,
}

impl Event {
    fn file(&self, name: &str) -> PathBuf {
        self.dir.0.join(name)
    }

    /// Production with a published start list of one act and the rack token.
    async fn start() -> Self {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let dir = TempDir::new();
        let file = dir.0.join("production.sqlite");
        let db = reloadable_sqlite::connect(&format!("{}?mode=rwc", url(&file)))
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        let seeded = TestApp::new(db).await;
        let admin = seeded.create_admin().await;
        let (club, club_id) = seeded.create_club_owner("Erika", "Musterverein").await;
        let act = seeded.add_single_act(&club, club_id, "Max").await;
        let production = server(&file, accepting()).await;

        let offline = Arc::new(AtomicBool::new(false));
        let pushes = Arc::new(Mutex::new(Vec::new()));
        let (cut, bodies) = (offline.clone(), pushes.clone());
        let router =
            production
                .router()
                .layer(middleware::from_fn(move |request: Request, next: Next| {
                    let (cut, bodies) = (cut.clone(), bodies.clone());
                    async move {
                        if cut.load(Ordering::SeqCst) {
                            return StatusCode::BAD_GATEWAY.into_response();
                        }
                        if request.uri().path() != "/api/command/push_public_plan" {
                            return next.run(request).await;
                        }
                        let (parts, body) = request.into_parts();
                        let bytes = axum::body::to_bytes(body, usize::MAX).await.unwrap();
                        bodies
                            .lock()
                            .unwrap()
                            .push(String::from_utf8(bytes.to_vec()).unwrap());
                        next.run(Request::from_parts(parts, Body::from(bytes)))
                            .await
                    }
                }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

        let name = ok(&production, STARTLIST, None).await[0]["name"]
            .as_str()
            .unwrap()
            .to_string();

        Self {
            name,
            dir,
            production,
            admin,
            address,
            offline,
            pushes,
            act,
        }
    }

    fn pushing(&self, token: &str) -> RackConfig {
        RackConfig {
            push_url: Some(format!("http://{}", self.address).parse().unwrap()),
            token: Some(token.into()),
        }
    }

    /// `make download`, then the rack starts on the copy.
    async fn download(&self) -> TestApp {
        let file = self.file("rack.sqlite");
        copy_database(&self.file("production.sqlite"), &file);
        server(&file, self.pushing(TOKEN)).await
    }

    async fn switch(&self, on: bool) {
        command(
            &self.production,
            &self.admin,
            "set_rack_in_charge",
            json!({ "in_charge": on }),
        )
        .await;
    }

    /// Production in charge handed over, and the rack with it.
    async fn hand_over(&self) -> TestApp {
        self.switch(true).await;
        self.download().await
    }

    async fn last_push(&self) -> String {
        self.pushes.lock().unwrap().last().cloned().expect("a push")
    }

    /// What the public start list page gets from production.
    async fn public(&self, uri: &str) -> Value {
        ok(&self.production, uri, None).await
    }

    async fn push_with(&self, token: Option<&str>, body: String) -> StatusCode {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let mut request = reqwest::Client::new()
            .post(format!(
                "http://{}/api/command/push_public_plan",
                self.address
            ))
            .header("content-type", "application/json")
            .body(body);
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        request.send().await.unwrap().status()
    }
}

async fn ok(app: &TestApp, uri: &str, cookie: Option<&str>) -> Value {
    let response = app.get(uri, cookie).await;
    assert_eq!(
        response.status,
        StatusCode::OK,
        "{uri}: {:?}",
        response.body
    );
    response.body
}

async fn command(app: &TestApp, cookie: &str, name: &str, body: Value) -> Value {
    let response = app
        .post(&format!("/api/command/{name}"), body, Some(cookie))
        .await;
    assert_eq!(
        response.status,
        StatusCode::OK,
        "{name}: {:?}",
        response.body
    );
    response.body
}

async fn rename_act(app: &TestApp, admin: &str, act: ActId, name: &str) {
    command(
        app,
        admin,
        "edit_club_act",
        json!({ "id": act, "name": name }),
    )
    .await;
}

async fn push(rack: &TestApp, admin: &str) {
    let pushed = rack.push_plan().await;
    let settings = ok(rack, "/api/query/get_rack_settings", Some(admin)).await;
    assert!(pushed, "{settings}");
}

/// The error the rack shows after a push that failed.
async fn failed_push(rack: &TestApp, admin: &str) -> String {
    assert!(!rack.push_plan().await);
    ok(rack, "/api/query/get_rack_settings", Some(admin)).await["push"]["last_error"]
        .as_str()
        .unwrap()
        .to_string()
}

fn act_names(startlist: &Value) -> Vec<&str> {
    startlist
        .as_array()
        .unwrap()
        .iter()
        .map(|act| act["name"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn production_shows_the_plan_of_the_rack() {
    let event = Event::start().await;
    let rack = event.hand_over().await;
    rename_act(&rack, &event.admin, event.act, "Neue Kür").await;
    command(&rack, &event.admin, "timeplan_forward", json!({})).await;

    push(&rack, &event.admin).await;

    assert_eq!(act_names(&event.public(STARTLIST).await), ["Neue Kür"]);
    // The rack's answers as an anonymous visitor got them, not predicted anew.
    for uri in [STARTLIST, "/api/query/list_categories?public=true"] {
        assert_eq!(event.public(uri).await, ok(&rack, uri, None).await, "{uri}");
    }
    let sent: Value = serde_json::from_str(&event.last_push().await).unwrap();
    assert_eq!(event.public(TIMEPLAN).await, sent["plan"]["timeplan"]);
    // Anonymous viewers get it without `public` too.
    assert_eq!(
        event.public("/api/query/predict_timeplan").await,
        sent["plan"]["timeplan"]
    );
    let status = event.public("/api/query/get_rack_status").await;
    assert_eq!(status["in_charge"], true);
    assert_eq!(status["plan"]["outdated"], false);
    // The organizer team still sees production's own, internal view.
    let own = ok(
        &event.production,
        "/api/query/predict_timeplan",
        Some(&event.admin),
    )
    .await;
    assert_ne!(own, sent["plan"]["timeplan"]);
}

#[tokio::test]
async fn nothing_internal_leaves_the_rack() {
    let event = Event::start().await;
    let rack = event.hand_over().await;
    command(
        &rack,
        &event.admin,
        "add_timeplan_entry",
        json!({ "label": "Jurybesprechung", "duration_seconds": 600, "internal": true }),
    )
    .await;

    push(&rack, &event.admin).await;

    let sent = event.last_push().await;
    assert!(sent.contains("Mittagspause"), "{sent}");
    assert!(!sent.contains("Jurybesprechung"), "{sent}");
    assert!(!sent.contains("birthdate"), "{sent}");
    assert!(
        !event
            .public(TIMEPLAN)
            .await
            .to_string()
            .contains("Jurybesprechung")
    );
}

#[tokio::test]
async fn an_unpublished_start_list_pushes_nothing_and_is_not_shown() {
    let event = Event::start().await;
    let rack = event.hand_over().await;
    push(&rack, &event.admin).await;
    set_startlist_published(&rack.db, false).await;

    push(&rack, &event.admin).await;

    let sent: Value = serde_json::from_str(&event.last_push().await).unwrap();
    assert_eq!(sent["plan"], Value::Null);
    for uri in [STARTLIST, TIMEPLAN] {
        let response = event.production.get(uri, None).await;
        assert_eq!(response.status, StatusCode::FORBIDDEN, "{uri}");
    }
    let status = event.public("/api/query/get_system_status").await;
    assert_eq!(status["startlist_published"], false);
}

#[tokio::test]
async fn only_the_rack_token_pushes() {
    let event = Event::start().await;
    let rack = event.hand_over().await;
    push(&rack, &event.admin).await;
    let body = event.last_push().await;

    for token in [None, Some(""), Some("test-rack-tokeN"), Some("test-rack")] {
        assert_eq!(
            event.push_with(token, body.clone()).await,
            StatusCode::UNAUTHORIZED,
            "{token:?}"
        );
    }
    // A login is no token.
    let response = event
        .production
        .post(
            "/api/command/push_public_plan",
            serde_json::from_str(&body).unwrap(),
            Some(&event.admin),
        )
        .await;
    assert_eq!(response.status, StatusCode::UNAUTHORIZED);

    let wrong = server(&event.file("rack.sqlite"), event.pushing("wrong")).await;
    assert_eq!(
        failed_push(&wrong, &event.admin).await,
        "Der Server lehnt das Token ab."
    );

    // The token never reaches a browser.
    for app in [&event.production, &rack] {
        for uri in [
            "/api/query/get_rack_settings",
            "/api/query/get_system_settings",
        ] {
            let body = ok(app, uri, Some(&event.admin)).await.to_string();
            assert!(!body.contains(TOKEN), "{uri}: {body}");
        }
    }
}

#[tokio::test]
async fn a_server_without_a_token_takes_no_push_and_cannot_hand_over() {
    let event = Event::start().await;
    let rack = event.hand_over().await;
    push(&rack, &event.admin).await;
    let body = serde_json::from_str::<Value>(&event.last_push().await).unwrap();
    let file = event.file("other.sqlite");
    copy_database(&event.file("production.sqlite"), &file);

    for app in [server(&file, RackConfig::default()).await, rack] {
        let response = app
            .request(
                Method::POST,
                "/api/command/push_public_plan",
                Some(body.clone()),
                None,
            )
            .await;
        assert_eq!(response.status, StatusCode::UNAUTHORIZED);
        let response = app
            .post(
                "/api/command/set_rack_in_charge",
                json!({ "in_charge": true }),
                Some(&event.admin),
            )
            .await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST);
    }
}

#[tokio::test]
async fn only_system_admins_switch_and_see_the_settings() {
    let event = Event::start().await;
    let organizer = event.production.create_organizer().await;
    let response = event
        .production
        .post(
            "/api/command/set_rack_in_charge",
            json!({ "in_charge": true }),
            Some(&organizer),
        )
        .await;
    assert_eq!(response.status, StatusCode::FORBIDDEN);
    let response = event
        .production
        .get("/api/query/get_rack_settings", Some(&organizer))
        .await;
    assert_eq!(response.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn pushes_are_refused_while_the_rack_is_not_in_charge() {
    let event = Event::start().await;
    let rack = event.download().await;
    assert_eq!(
        failed_push(&rack, &event.admin).await,
        "Auf dem Server ist der Rack-Betrieb ausgeschaltet."
    );

    event.switch(true).await;
    push(&rack, &event.admin).await;
    rename_act(&rack, &event.admin, event.act, "Neue Kür").await;
    push(&rack, &event.admin).await;

    // Taking the event back forgets the rack's plan.
    event.switch(false).await;
    assert_eq!(
        act_names(&event.public(STARTLIST).await),
        [event.name.as_str()]
    );
    event.switch(true).await;
    assert_eq!(
        event.public("/api/query/get_rack_status").await["plan"],
        Value::Null
    );
}

#[tokio::test]
async fn an_older_or_broken_push_changes_nothing() {
    let event = Event::start().await;
    let rack = event.hand_over().await;
    push(&rack, &event.admin).await;
    let older = event.last_push().await;
    rename_act(&rack, &event.admin, event.act, "Neue Kür").await;
    tokio::time::sleep(Duration::from_millis(2)).await;
    push(&rack, &event.admin).await;

    assert_eq!(event.push_with(Some(TOKEN), older.clone()).await, 200);
    let future = json!({ "made_at": "2999-01-01T00:00:00Z", "plan": null });
    assert_eq!(
        event.push_with(Some(TOKEN), future.to_string()).await,
        StatusCode::BAD_REQUEST
    );
    let mut broken: Value = serde_json::from_str(&older).unwrap();
    broken["made_at"] = json!("2999-01-01T00:00:00Z");
    broken["plan"] = json!({ "startlist": "all of them" });
    assert!(
        event
            .push_with(Some(TOKEN), broken.to_string())
            .await
            .is_client_error()
    );
    let large = json!({ "made_at": "2026-01-01T00:00:00Z", "plan": "x".repeat(5 * 1024 * 1024) });
    assert_eq!(
        event.push_with(Some(TOKEN), large.to_string()).await,
        StatusCode::PAYLOAD_TOO_LARGE
    );

    assert_eq!(act_names(&event.public(STARTLIST).await), ["Neue Kür"]);
}

#[tokio::test]
async fn an_outage_keeps_the_last_plan_until_the_rack_is_back() {
    let event = Event::start().await;
    let rack = event.hand_over().await;
    push(&rack, &event.admin).await;
    let before = event.public(TIMEPLAN).await;
    let last_success = ok(&rack, "/api/query/get_rack_settings", Some(&event.admin)).await["push"]
        ["last_success"]
        .clone();

    event.offline.store(true, Ordering::SeqCst);
    rename_act(&rack, &event.admin, event.act, "Neue Kür").await;
    assert_eq!(
        failed_push(&rack, &event.admin).await,
        "Der Server antwortet mit Fehler 502."
    );
    let settings = ok(&rack, "/api/query/get_rack_settings", Some(&event.admin)).await;
    assert_eq!(settings["push"]["last_success"], last_success);
    age_plan(&event).await;
    assert_eq!(event.public(TIMEPLAN).await, before);
    assert_eq!(
        event.public("/api/query/get_rack_status").await["plan"]["outdated"],
        true
    );

    event.offline.store(false, Ordering::SeqCst);
    push(&rack, &event.admin).await;

    assert_eq!(act_names(&event.public(STARTLIST).await), ["Neue Kür"]);
    assert_eq!(
        event.public("/api/query/get_rack_status").await["plan"]["outdated"],
        false
    );
    let settings = ok(&rack, "/api/query/get_rack_settings", Some(&event.admin)).await;
    assert_eq!(settings["push"]["last_error"], Value::Null);
}

#[tokio::test]
async fn an_unreachable_server_is_named() {
    let event = Event::start().await;
    let file = event.file("production.sqlite");
    // Nothing listens on port 1.
    let rack = RackConfig {
        push_url: Some("http://127.0.0.1:1".parse().unwrap()),
        token: Some(TOKEN.into()),
    };
    let copy = event.file("lonely.sqlite");
    copy_database(&file, &copy);
    let rack = server(&copy, rack).await;

    assert_eq!(
        failed_push(&rack, &event.admin).await,
        "Der Server ist nicht erreichbar."
    );
}

#[tokio::test]
async fn a_change_on_the_rack_is_pushed_by_itself() {
    let event = Event::start().await;
    let rack = event.hand_over().await;
    rack.start_pushing();
    let shows = |name: String| {
        let event = &event;
        async move {
            tokio::time::timeout(Duration::from_secs(10), async {
                while event.production.get(STARTLIST, None).await.body[0]["name"] != name.as_str()
                    || event.pushes.lock().unwrap().is_empty()
                {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            })
            .await
            .unwrap_or_else(|_| panic!("production never showed {name}"));
        }
    };
    shows(event.name.clone()).await;

    rename_act(&rack, &event.admin, event.act, "Neue Kür").await;

    shows("Neue Kür".into()).await;
}

#[tokio::test]
async fn open_pages_on_production_hear_of_a_push() {
    let event = Event::start().await;
    // Production's own start list is unpublished, the rack's is not.
    let rack = event.hand_over().await;
    set_startlist_published(
        &reloadable_sqlite::connect(&url(&event.file("production.sqlite")))
            .await
            .unwrap(),
        false,
    )
    .await;
    let mut ws = Ws::try_connect(event.address, "/api/ws/live", None)
        .await
        .unwrap();
    ws.send(json!({ "topics": ["timeplan"] })).await;
    assert_eq!(ws.next().await["type"], "subscribed");

    push(&rack, &event.admin).await;

    assert_eq!(
        ws.next().await,
        json!({ "type": "changed", "topic": "timeplan" })
    );
    assert_eq!(
        act_names(&event.public(STARTLIST).await),
        [event.name.as_str()]
    );

    // Back after an outage with the same plan: pages drop their note at once.
    age_plan(&event).await;
    push(&rack, &event.admin).await;

    assert_eq!(
        ws.next().await,
        json!({ "type": "changed", "topic": "timeplan" })
    );
}

/// As if the last push was a while ago.
async fn age_plan(event: &Event) {
    sqlx::query("UPDATE rack_takeover SET received_at = received_at - 120000")
        .execute(
            &reloadable_sqlite::connect(&url(&event.file("production.sqlite")))
                .await
                .unwrap(),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn a_copied_plan_makes_nothing_public() {
    let event = Event::start().await;
    let rack = event.hand_over().await;
    push(&rack, &event.admin).await;
    let file = event.file("laptop.sqlite");
    copy_database(&event.file("production.sqlite"), &file);
    let laptop = server(&file, RackConfig::default()).await;
    set_startlist_published(&laptop.db, false).await;
    let mut ws = Ws::try_connect(laptop.serve().await, "/api/ws/live", None)
        .await
        .unwrap();
    ws.send(json!({ "topics": ["timeplan"] })).await;
    assert_eq!(ws.next().await["type"], "subscribed");

    // Events arrive in order: a `resync` next means the change was withheld.
    laptop.live.publish(Topic::Timeplan);
    laptop.live.publish(LiveEvent::Resync);

    assert_eq!(ws.next().await, json!({ "type": "resync" }));
}

/// The commands that stay while the rack is in charge.
const ALLOWED: [&str; 8] = [
    "login",
    "logout",
    "request_password_reset",
    "reset_password",
    "push_public_plan",
    "set_rack_in_charge",
    "reload_db",
    "poll_display",
];

const LOCKED: &str = "Der Wettkampf läuft gerade auf dem Server in der Halle. \
                      Änderungen sind hier gesperrt.";

async fn locked(app: &TestApp, admin: &str) -> bool {
    let response = app
        .post(
            "/api/command/set_startlist_published",
            json!({ "published": true }),
            Some(admin),
        )
        .await;
    match response.status {
        StatusCode::OK => false,
        StatusCode::CONFLICT => true,
        status => panic!("{status}: {:?}", response.body),
    }
}

#[tokio::test]
async fn every_command_is_refused_while_the_rack_is_in_charge() {
    let event = Event::start().await;
    event.switch(true).await;
    let commands: Vec<String> = get_api_openapi()
        .paths
        .paths
        .keys()
        .filter_map(|path| path.strip_prefix("/api/command/").map(str::to_string))
        .collect();
    assert!(commands.len() > 100);
    for allowed in ALLOWED {
        assert!(commands.iter().any(|c| c == allowed), "{allowed} is gone");
    }

    for name in &commands {
        let response = event
            .production
            .post(
                &format!("/api/command/{name}"),
                json!({}),
                Some(&event.admin),
            )
            .await;
        let refused = response.body["message"] == LOCKED;
        assert_eq!(
            refused,
            !ALLOWED.contains(&name.as_str()),
            "{name}: {} {:?}",
            response.status,
            response.body
        );
        if name == "set_rack_in_charge" {
            event.switch(true).await;
        }
    }
    // The player's socket is told why, and not to retry.
    let mut player = Ws::connect(
        event.address,
        "/api/ws/player?mode=controller",
        &event.admin,
    )
    .await;
    let (code, reason) = player.close_frame().await.expect("a close frame");
    assert_eq!(code, ACCESS_LOST);
    assert!(reason.contains("Server in der Halle"), "{reason}");
    // Reading works.
    ok(
        &event.production,
        "/api/query/list_timeplan",
        Some(&event.admin),
    )
    .await;

    event.switch(false).await;
    assert!(!locked(&event.production, &event.admin).await);
}

#[tokio::test]
async fn a_copied_switch_neither_locks_the_rack_nor_comes_back() {
    let event = Event::start().await;
    let rack = event.hand_over().await;
    push(&rack, &event.admin).await;
    assert!(!locked(&rack, &event.admin).await);
    // Downloaded again, now with a received plan in the database.
    let rack = event.download().await;
    assert!(!locked(&rack, &event.admin).await);
    assert_eq!(
        ok(&rack, "/api/query/get_rack_status", None).await,
        json!({ "in_charge": false, "plan": null })
    );
    push(&rack, &event.admin).await;
    rename_act(&rack, &event.admin, event.act, "Neue Kür").await;

    // `make sync-up`, then `reload_db` while production is still locked.
    copy_database(&event.file("rack.sqlite"), &event.file("production.sqlite"));
    command(&event.production, &event.admin, "reload_db", json!({})).await;

    assert_eq!(
        event.public("/api/query/get_rack_status").await,
        json!({ "in_charge": false, "plan": null })
    );
    assert_eq!(act_names(&event.public(STARTLIST).await), ["Neue Kür"]);
}

#[tokio::test]
async fn a_copy_without_rack_config_ignores_the_switch() {
    let event = Event::start().await;
    event.switch(true).await;
    let file = event.file("laptop.sqlite");
    copy_database(&event.file("production.sqlite"), &file);
    let laptop = server(&file, RackConfig::default()).await;

    assert!(!locked(&laptop, &event.admin).await);
    assert!(locked(&event.production, &event.admin).await);
}

/// Another release may have stored the plan, or a restored backup brought it.
#[tokio::test]
async fn an_unreadable_plan_counts_as_unpublished() {
    let event = Event::start().await;
    let rack = event.hand_over().await;
    push(&rack, &event.admin).await;
    sqlx::query("UPDATE rack_takeover SET plan = '{}'")
        .execute(&event.production.db)
        .await
        .unwrap();

    let status = event.public("/api/query/get_system_status").await;
    assert_eq!(status["startlist_published"], false);
    // Neither an error nor production's own, older list.
    for uri in [STARTLIST, TIMEPLAN] {
        let response = event.production.get(uri, None).await;
        assert_eq!(response.status, StatusCode::FORBIDDEN, "{uri}");
    }
    let settings = ok(
        &event.production,
        "/api/query/get_rack_settings",
        Some(&event.admin),
    )
    .await;
    assert_eq!(settings["in_charge"], true);

    event.switch(false).await;
    assert_eq!(act_names(&event.public(STARTLIST).await), [&event.name]);
}
