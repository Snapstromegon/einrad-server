//! The live bus over NATS (ADR 0038): several servers on one database. Needs
//! a container runtime, like the mail tests.

mod common;

use std::time::Duration;

use axum::http::StatusCode;
use common::{TestApp, in_memory_migrated, mailpit::free_port, ws::Ws};
use einrad_server::{
    config::NatsConfig,
    ids::UserId,
    live::{Event, Topic, nats},
};
use futures_util::StreamExt;
use serde_json::{Value, json};
use testcontainers::{
    ContainerAsync, GenericImage, ImageExt,
    core::{IntoContainerPort, WaitFor},
    runners::AsyncRunner,
};
use tokio::{
    sync::broadcast::Receiver,
    time::{interval, timeout},
};

const IMAGE: &str = "docker.io/library/nats";
const TAG: &str = "2.15.4-alpine";
/// Longer than the client's longest pause between two attempts (4 s).
const RECONNECT: Duration = Duration::from_secs(20);

/// A NATS server on a fixed port, so a restart keeps it.
async fn broker() -> (ContainerAsync<GenericImage>, String) {
    let port = free_port();
    let container = GenericImage::new(IMAGE, TAG)
        .with_wait_for(WaitFor::message_on_stderr("Server is ready"))
        .with_mapped_port(port, 4222.tcp())
        .with_cmd(["--user", "cup", "--pass", "geheim"])
        .start()
        .await
        .expect("failed to start NATS; is Docker (or Podman's socket) available?");
    (container, format!("nats://127.0.0.1:{port}"))
}

fn config(url: &str, prefix: &str) -> NatsConfig {
    NatsConfig {
        url: Some(url.into()),
        user: Some("cup".into()),
        password: Some("geheim".into()),
        subject_prefix: Some(prefix.into()),
    }
}

/// The first event of `bus` that is `wanted`.
async fn wait_for(events: &mut Receiver<Event>, wanted: Event) {
    timeout(RECONNECT, async {
        while events.recv().await.unwrap() != wanted {}
    })
    .await
    .unwrap_or_else(|_| panic!("no {wanted:?}"));
}

/// Connects `app` to the broker and waits until it is there.
async fn connect(app: &TestApp, url: &str, prefix: &str) {
    let mut events = app.live.subscribe();
    nats::start(&app.live, &config(url, prefix));
    wait_for(&mut events, Event::Resync).await;
}

/// Waits until events cross both ways. Repeats a topic no socket has, as the
/// first ones may overtake the other side's subscription at the broker.
async fn settle(a: &TestApp, b: &TestApp) {
    let topic = Topic::User(UserId::new());
    for (from, to) in [(a, b), (b, a)] {
        let mut events = to.live.subscribe();
        let mut again = interval(Duration::from_millis(50));
        let crossed = async {
            loop {
                tokio::select! {
                    event = events.recv() => if event.unwrap() == Event::Changed(topic) { return },
                    _ = again.tick() => from.live.publish(topic),
                }
            }
        };
        timeout(RECONNECT, crossed).await.expect("events cross");
    }
}

async fn socket(app: &TestApp) -> Ws {
    let address = app.serve().await;
    let mut ws = Ws::try_connect(address, "/api/ws/live", None)
        .await
        .unwrap();
    ws.send(json!({ "topics": ["timeplan", "startlist"] }))
        .await;
    assert_eq!(ws.next().await["type"], "subscribed");
    ws
}

fn changed(topic: &str) -> Value {
    json!({ "type": "changed", "topic": topic })
}

async fn add_entry(app: &TestApp, admin: &str) {
    let entry = json!({ "kind": "custom", "label": "Pause", "duration_seconds": 60 });
    let response = app
        .post("/api/command/add_timeplan_entry", entry, Some(admin))
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
}

#[tokio::test]
async fn events_cross_servers_of_one_deployment_exactly_once() {
    let (_broker, url) = broker().await;
    let a = TestApp::new(in_memory_migrated().await).await;
    let (b, other) = (a.second_instance().await, a.second_instance().await);
    let admin = a.create_admin().await;
    let raw = async_nats::ConnectOptions::with_user_and_password("cup".into(), "geheim".into())
        .connect(&url)
        .await
        .unwrap();
    let mut announced = raw.subscribe("one.resync").await.unwrap();
    raw.flush().await.unwrap();

    connect(&a, &url, "one").await;
    // A server that (re)connects tells the others, as they may have missed
    // its events.
    timeout(RECONNECT, announced.next()).await.unwrap().unwrap();
    connect(&b, &url, "one").await;
    connect(&other, &url, "two").await;
    settle(&a, &b).await;
    let (mut on_a, mut on_b, mut on_other) =
        (socket(&a).await, socket(&b).await, socket(&other).await);

    add_entry(&a, &admin).await;
    a.live.publish(Topic::Startlist);
    for ws in [&mut on_a, &mut on_b] {
        assert_eq!(ws.next().await, changed("timeplan"));
        assert_eq!(ws.next().await, changed("startlist"));
    }
    other.live.publish(Topic::Startlist);
    assert_eq!(on_other.next().await, changed("startlist"));

    // Unknown and malformed messages are dropped.
    for (subject, payload) in [("one.secrets", ""), ("one.timeplan", "x")] {
        raw.publish(subject, payload.into()).await.unwrap();
    }
    raw.publish("one.resync", "".into()).await.unwrap();
    raw.flush().await.unwrap();
    // Next for both: no echo and nothing of the other prefix came before.
    for ws in [&mut on_a, &mut on_b] {
        assert_eq!(ws.next().await, json!({ "type": "resync" }));
    }
}

#[tokio::test]
async fn a_broker_outage_fails_nothing_and_ends_in_a_resync() {
    let (broker, url) = broker().await;
    let a = TestApp::new(in_memory_migrated().await).await;
    let b = a.second_instance().await;
    let admin = a.create_admin().await;
    connect(&a, &url, "cup").await;
    connect(&b, &url, "cup").await;
    settle(&a, &b).await;
    let (mut on_a, mut on_b) = (socket(&a).await, socket(&b).await);

    broker.stop().await.unwrap();
    add_entry(&a, &admin).await;
    assert_eq!(on_a.next().await, changed("timeplan"));

    broker.start().await.unwrap();
    for ws in [&mut on_a, &mut on_b] {
        assert_eq!(ws.next_within(RECONNECT).await, json!({ "type": "resync" }));
    }
    add_entry(&a, &admin).await;
    on_b.wait_for("the timeplan", |m| *m == changed("timeplan"))
        .await;
}

#[tokio::test]
async fn an_unreachable_broker_changes_nothing_for_this_server() {
    let app = TestApp::new(in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    nats::start(
        &app.live,
        &config(&format!("nats://127.0.0.1:{}", free_port()), "cup"),
    );
    let mut ws = socket(&app).await;

    add_entry(&app, &admin).await;

    assert_eq!(ws.next().await, changed("timeplan"));
}
