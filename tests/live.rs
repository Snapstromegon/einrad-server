//! Integration tests for the live events (ADR 0038) over the websocket
//! `/api/ws/live`, and which commands publish them.

mod common;

use std::{collections::BTreeSet, time::Duration};

use axum::http::StatusCode;
use common::{TestApp, in_memory_migrated, set_startlist_published, ws::Ws};
use einrad_server::{
    ids::{ActId, UserId},
    jwt::JWTClaims,
    live::{CAPACITY, Event, Topic},
    player::{PING_EVERY, Playback, PlaybackState},
    roles::Role,
};
use serde_json::{Value, json};
use tokio::sync::broadcast::error::TryRecvError;

const PATH: &str = "/api/ws/live";

async fn app() -> TestApp {
    TestApp::new(in_memory_migrated().await).await
}

/// A socket with `topics` subscribed; anonymous without a cookie.
async fn subscribe(app: &TestApp, cookie: Option<&str>, topics: &[Topic]) -> Ws {
    let address = app.serve().await;
    let mut ws = Ws::try_connect(address, PATH, cookie)
        .await
        .unwrap_or_else(|status| panic!("upgrade refused with {status}"));
    let names: Vec<_> = topics.iter().map(Topic::to_string).collect();
    ws.send(json!({ "topics": names })).await;
    assert_eq!(ws.next().await["type"], "subscribed");
    ws
}

fn changed(topic: Topic) -> Value {
    json!({ "type": "changed", "topic": topic.to_string() })
}

async fn assert_delivered(app: &TestApp, ws: &mut Ws, topic: Topic) {
    app.live.publish(topic);
    assert_eq!(ws.next().await, changed(topic));
}

/// A socket handles the events in order, so a `resync`, which everyone gets,
/// arriving next means the event before it was withheld.
async fn assert_withheld(app: &TestApp, ws: &mut Ws, topic: Topic) {
    app.live.publish(topic);
    app.live.publish(Event::Resync);
    assert_eq!(ws.next().await, json!({ "type": "resync" }));
}

async fn command(app: &TestApp, cookie: &str, name: &str, body: Value) {
    let response = app
        .post(&format!("/api/command/{name}"), body, Some(cookie))
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
}

fn entry() -> Value {
    json!({ "kind": "custom", "label": "Pause", "duration_seconds": 60 })
}

async fn set_roles(app: &TestApp, admin: &str, user: UserId, roles: &[&str]) {
    let body = json!({ "user_id": user, "roles": roles });
    command(app, admin, "set_user_roles", body).await;
}

#[tokio::test]
async fn a_published_timeplan_reaches_anonymous_viewers() {
    let app = app().await;
    let admin = app.create_admin().await;
    let mut ws = subscribe(&app, None, &[Topic::Timeplan]).await;

    command(&app, &admin, "add_timeplan_entry", entry()).await;

    assert_eq!(ws.next().await, changed(Topic::Timeplan));
    // Not subscribed.
    assert_withheld(&app, &mut ws, Topic::Startlist).await;
}

#[tokio::test]
async fn subscriptions_can_change() {
    let app = app().await;
    let mut ws = subscribe(&app, None, &[Topic::Timeplan]).await;

    ws.send(json!({ "topics": ["startlist"] })).await;
    assert_eq!(
        ws.next().await,
        json!({ "type": "subscribed", "topics": ["startlist"] })
    );

    assert_delivered(&app, &mut ws, Topic::Startlist).await;
    assert_withheld(&app, &mut ws, Topic::Timeplan).await;
}

#[tokio::test]
async fn an_unpublished_start_list_is_for_those_who_may_see_it() {
    let app = app().await;
    set_startlist_published(&app.db, false).await;
    let speaker = app.create_user_with_roles("Max", &["moderation"]).await;
    let other = app.create_user_with_roles("Erika", &["treasurer"]).await;
    let topics = [Topic::Timeplan, Topic::Startlist];
    let mut anonymous = subscribe(&app, None, &topics).await;
    let mut speaker = subscribe(&app, Some(&app.cookie_for(speaker)), &topics).await;
    let mut other = subscribe(&app, Some(&app.cookie_for(other)), &topics).await;

    for topic in topics {
        app.live.publish(topic);
    }
    app.live.publish(Event::Resync);
    for topic in topics {
        assert_eq!(speaker.next().await, changed(topic));
    }
    for withheld in [&mut anonymous, &mut other] {
        assert_eq!(withheld.next().await, json!({ "type": "resync" }));
    }
}

#[tokio::test]
async fn check_ins_and_displays_are_for_those_who_may_list_them() {
    let app = app().await;
    let topics = [Topic::CheckIn, Topic::Displays];
    let desk = app.create_user_with_roles("Max", &["check_in"]).await;
    let music = app
        .create_user_with_roles("Moritz", &["music_control"])
        .await;
    let other = app.create_user_with_roles("Erika", &["moderation"]).await;
    let mut desk = subscribe(&app, Some(&app.cookie_for(desk)), &topics).await;
    let mut music = subscribe(&app, Some(&app.cookie_for(music)), &topics).await;
    let mut other = subscribe(&app, Some(&app.cookie_for(other)), &topics).await;
    let mut anonymous = subscribe(&app, None, &topics).await;

    for topic in topics {
        app.live.publish(topic);
    }
    app.live.publish(Event::Resync);

    assert_eq!(desk.next().await, changed(Topic::CheckIn));
    for topic in topics {
        assert_eq!(music.next().await, changed(topic));
    }
    for withheld in [&mut desk, &mut other, &mut anonymous] {
        assert_eq!(withheld.next().await, json!({ "type": "resync" }));
    }
}

#[tokio::test]
async fn roles_count_as_they_are_now() {
    let app = app().await;
    set_startlist_published(&app.db, false).await;
    let admin = app.create_admin().await;
    let max = app.create_user_with_roles("Max", &["moderation"]).await;
    let erika = app.create_user("Erika", false).await;
    let topics = [Topic::Timeplan, Topic::User(max), Topic::User(erika)];
    let mut ws = subscribe(&app, Some(&app.cookie_for(max)), &topics).await;
    assert_delivered(&app, &mut ws, Topic::Timeplan).await;

    set_roles(&app, &admin, max, &[]).await;
    // Max hears of it, though the timeplan is no longer for Max.
    assert_eq!(ws.next().await, changed(Topic::User(max)));
    assert_withheld(&app, &mut ws, Topic::Timeplan).await;

    set_roles(&app, &admin, max, &["moderation"]).await;
    assert_eq!(ws.next().await, changed(Topic::User(max)));
    assert_delivered(&app, &mut ws, Topic::Timeplan).await;

    // Someone else's events, even when asked for.
    set_roles(&app, &admin, erika, &["check_in"]).await;
    assert_withheld(&app, &mut ws, Topic::User(erika)).await;
}

#[tokio::test]
async fn a_deleted_user_gets_nothing_protected() {
    let app = app().await;
    set_startlist_published(&app.db, false).await;
    let max = app.create_user_with_roles("Max", &["moderation"]).await;
    let topics = [Topic::Timeplan, Topic::User(max)];
    let mut ws = subscribe(&app, Some(&app.cookie_for(max)), &topics).await;
    assert_delivered(&app, &mut ws, Topic::Timeplan).await;

    sqlx::query("DELETE FROM users WHERE id = ?")
        .bind(max)
        .execute(&app.db)
        .await
        .unwrap();

    assert_withheld(&app, &mut ws, Topic::Timeplan).await;
    assert_withheld(&app, &mut ws, Topic::User(max)).await;
}

#[tokio::test]
async fn an_expired_login_gets_nothing_protected() {
    let app = app().await;
    set_startlist_published(&app.db, false).await;
    let max = app.create_user_with_roles("Max", &["moderation"]).await;
    // Tokens count for 60 s past their expiry: this one for two more.
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let claims = JWTClaims::new(max, u64::try_from(now - 58).unwrap());
    let token =
        jsonwebtoken::encode(&app.jwt.get_header(), &claims, app.jwt.encoding_key()).unwrap();
    let mut ws = subscribe(&app, Some(&format!("jwt={token}")), &[Topic::Timeplan]).await;
    assert_delivered(&app, &mut ws, Topic::Timeplan).await;

    tokio::time::sleep(Duration::from_millis(3500)).await;

    assert_withheld(&app, &mut ws, Topic::Timeplan).await;
}

#[tokio::test]
async fn publishing_and_unpublishing_apply_to_open_sockets() {
    let app = app().await;
    let admin = app.create_admin().await;
    let mut ws = subscribe(&app, None, &[Topic::Timeplan]).await;
    assert_delivered(&app, &mut ws, Topic::Timeplan).await;

    let publish = |published: bool| json!({ "published": published });
    command(&app, &admin, "set_startlist_published", publish(false)).await;
    // The command's own notice is already withheld.
    assert_withheld(&app, &mut ws, Topic::Timeplan).await;

    command(&app, &admin, "set_startlist_published", publish(true)).await;
    assert_eq!(ws.next().await, changed(Topic::Timeplan));
}

#[tokio::test]
async fn a_socket_that_lagged_is_told_to_resync() {
    let app = app().await;
    let mut ws = subscribe(&app, None, &[Topic::Timeplan]).await;

    // Without yielding, so the socket's task can't keep up.
    for _ in 0..=CAPACITY {
        app.live.publish(Topic::Timeplan);
    }

    assert_eq!(ws.next().await, json!({ "type": "resync" }));
}

#[tokio::test]
async fn unknown_topics_are_refused_and_the_socket_stays() {
    let app = app().await;
    let mut ws = subscribe(&app, None, &[Topic::Timeplan]).await;

    ws.send(json!({ "topics": ["startlist", "secrets"] })).await;
    let refused = ws.next().await;
    assert_eq!(refused["type"], "error", "{refused}");
    ws.send_text("not json").await;
    assert_eq!(ws.next().await["type"], "error");

    // The subscription is as before.
    assert_delivered(&app, &mut ws, Topic::Timeplan).await;
    assert_withheld(&app, &mut ws, Topic::Startlist).await;
}

#[tokio::test]
async fn an_oversized_message_closes_the_socket() {
    let app = app().await;
    let mut ws = subscribe(&app, None, &[]).await;

    ws.send(json!({ "topics": ["x".repeat(5000)] })).await;

    ws.closed().await;
}

#[tokio::test]
async fn a_failed_command_publishes_nothing() {
    let app = app().await;
    let admin = app.create_admin().await;
    sqlx::query(
        "CREATE TRIGGER fail BEFORE INSERT ON timeplan BEGIN SELECT RAISE(ABORT, 'no'); END",
    )
    .execute(&app.db)
    .await
    .unwrap();
    let mut events = app.live.subscribe();

    let response = app
        .post("/api/command/add_timeplan_entry", entry(), Some(&admin))
        .await;

    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(events.try_recv(), Err(TryRecvError::Empty));
}

#[tokio::test]
async fn reloading_the_database_tells_everyone_to_resync() {
    let app = app().await;
    let admin = app.create_admin().await;
    let mut events = app.live.subscribe();

    command(&app, &admin, "reload_db", json!({})).await;

    assert_eq!(events.try_recv(), Ok(Event::Resync));
}

const TIMEPLAN: &[&str] = &["Topic::Timeplan"];
const BOTH: &[&str] = &["Topic::Timeplan", "Topic::Startlist"];
const RESYNC: &[&str] = &["Event::Resync"];
const CHECK_IN: &[&str] = &["Topic::CheckIn"];
const DISPLAYS: &[&str] = &["Topic::Displays"];

/// What each command publishes; every other command is in [`SILENT`].
const PUBLISHING: &[(&[&str], &str)] = &[
    (
        TIMEPLAN,
        "add_timeplan_entry edit_timeplan_entry delete_timeplan_entry move_timeplan_up
         move_timeplan_down timeplan_forward timeplan_backward set_block_order
         reset_block_order combine_blocks set_block_warmup set_act_music_started add_heat
         edit_heat delete_heat set_heat_skip add_final edit_final delete_final
         set_final_placement set_final_published schedule_rerun remove_rerun set_video_playback
         link_kuerfoto_from_source link_kuerfoto_url retry_kuerfoto unlink_kuerfoto
         show_award set_award_place save_award_group delete_award_group save_info_board_state
         delete_info_board_state",
    ),
    (
        BOTH,
        "set_startlist_published add_category edit_category delete_category move_category_up
         move_category_down create_club_group delete_club_group rename_club_group
         set_club_group_members set_club_group_type edit_club_act set_act_order
         set_act_withdrawn edit_rider replace_act_rider leave_pair link_pair
         dissolve_pair request_pair set_single rename_club import_competition
         create_competition edit_competition decide_video_application set_start_numbers_sealed
         set_act_format",
    ),
    (
        &["Topic::Timeplan", "Topic::Startlist", "Topic::CheckIn"],
        "delete_rider",
    ),
    (CHECK_IN, "add_rider set_checked_in"),
    (
        DISPLAYS,
        "poll_display rename_display revoke_display delete_display",
    ),
    (&["Topic::User"], "set_user_roles"),
    (RESYNC, "restore_db_backup reload_db"),
];

/// Commands that change nothing a topic stands for.
const SILENT: &str = "
    add_club_judge add_sponsor assign_judge clear_act_song create_award_groups
    create_booking create_club
    create_db_backup delete_all_video_downloads delete_booking delete_club_judge
    delete_db_backups delete_federation_representative
    delete_federation_representative_group delete_nextcloud_profile
    delete_video_application_pdf delete_video_download delete_video_share_root
    dissolve_double_jury edit_booking
    edit_club_judge edit_jury_session edit_jury_unit edit_video_qualification_settings
    image_support import_federation_representative_preset login logout move_award_group
    move_judge_registrations
    pair_display preview_club_mail preview_competition_import refresh_images
    register remove_break_image remove_competition_logo remove_sponsor
    renormalize_all_songs renormalize_song reorder_sponsors request_pairing_code
    request_password_reset resend_mail_validation reset_password resolve_unmapped_registration
    retry_video_download save_act_song save_double_jury
    save_federation_representative
    save_federation_representative_group save_nextcloud_profile save_video_application
    save_video_share_root seat_judge send_club_mail set_assignment_absent
    set_break_image set_club_responsible set_competition_logo set_fee_waived set_ffmpeg_max_jobs
    set_image_source set_jury_deployments_override set_jury_plan_published set_jury_sessions
    set_official_video_form_url set_original_song set_photo_hidden set_song_checked
    set_video_downloads set_video_form_pdf set_video_size_limits substitute_reserve
    test_nextcloud_profile test_video_share_root unassign_judge update_sponsor
    upload_sponsor_image verify_email";

/// A new command has to be listed above: does it change something a topic
/// stands for?
#[test]
fn every_command_publishes_what_the_table_says() {
    let directory = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/http_server/routes/command"
    );
    let mut unlisted: BTreeSet<String> = std::fs::read_dir(directory)
        .unwrap()
        .map(|file| {
            let path = file.unwrap().path();
            path.file_stem().unwrap().to_str().unwrap().to_owned()
        })
        .collect();
    let silent = [(&[][..], SILENT)];
    for (published, commands) in PUBLISHING.iter().chain(&silent) {
        for command in commands.split_whitespace() {
            assert!(
                unlisted.remove(command),
                "{command}: missing or listed twice"
            );
            let source = std::fs::read_to_string(format!("{directory}/{command}.rs")).unwrap();
            for event in [
                "Topic::Timeplan",
                "Topic::Startlist",
                "Topic::User",
                "Topic::CheckIn",
                "Topic::Displays",
                "Event::Resync",
            ] {
                assert_eq!(
                    source.contains(&format!("live.publish({event}")),
                    published.contains(&event),
                    "{command} and {event}"
                );
            }
        }
    }
    assert!(unlisted.is_empty(), "not in the table: {unlisted:?}");
}

/// A music control that reports what it plays in its own browser.
async fn music_control(app: &TestApp, admin: &str) -> Ws {
    let address = app.serve().await;
    let mut control = Ws::connect(address, "/api/ws/player?mode=controller", admin).await;
    assert_eq!(control.next().await["type"], "state");
    control
}

fn local_playback(act_id: ActId, state: &str, position: f64, volume: f64) -> Value {
    json!({
        "type": "local_playback",
        "act_id": act_id,
        "original": false,
        "state": state,
        "position": position,
        "duration": 180.0,
        "volume": volume,
    })
}

/// The message for a viewer who may see `volume`, `None` for one who may not.
fn playback(act_id: ActId, state: &str, position: f64, volume: Option<f64>) -> Value {
    let mut message = local_playback(act_id, state, position, 0.0);
    message.as_object_mut().unwrap().remove("type");
    message["volume"] = json!(volume);
    json!({ "type": "playback", "playback": message })
}

#[tokio::test]
async fn playback_reaches_those_who_may_see_it() {
    let app = app().await;
    let speaker = app.create_user_with_roles("Max", &["moderation"]).await;
    let other = app.create_user_with_roles("Erika", &["treasurer"]).await;
    let topics = [Topic::Playback];
    let mut speaker = subscribe(&app, Some(&app.cookie_for(speaker)), &topics).await;
    let mut other = subscribe(&app, Some(&app.cookie_for(other)), &topics).await;
    let mut anonymous = subscribe(&app, None, &topics).await;
    let admin = app.create_admin().await;
    let mut control = music_control(&app, &admin).await;
    let act = ActId::new();

    control.send(local_playback(act, "paused", 12.5, 0.8)).await;
    assert_eq!(speaker.next().await, playback(act, "paused", 12.5, None));
    // Reported again as it was: nothing new.
    control.send(local_playback(act, "paused", 12.5, 0.8)).await;
    control.send(local_playback(act, "paused", 12.5, 0.5)).await;
    assert_eq!(speaker.next().await, playback(act, "paused", 12.5, None));

    // Closing the music control ends it.
    control.close().await;
    assert_eq!(speaker.next().await["playback"]["state"], "idle");

    app.live.publish(Event::Resync);
    for withheld in [&mut other, &mut anonymous] {
        assert_eq!(withheld.next().await, json!({ "type": "resync" }));
    }
}

#[tokio::test]
async fn a_players_reports_are_passed_on_with_its_volume() {
    let app = app().await;
    let admin = app.create_admin().await;
    let mut speaker = subscribe(&app, Some(&admin), &[Topic::Playback]).await;
    let address = app.serve().await;
    let mut player = Ws::connect(address, "/api/ws/player?mode=player", &admin).await;
    assert_eq!(player.next().await["type"], "active");
    let mut control = Ws::connect(address, "/api/ws/player?mode=controller", &admin).await;
    let state = control.next().await;
    control
        .send(json!({ "type": "select_player", "player_id": state["players"][0]["id"] }))
        .await;

    let report = json!({
        "type": "status",
        "state": "playing",
        "position": 3.0,
        "duration": 180.0,
        "volume": 0.4,
        "file": null,
        "error": null,
        "unlocked": true,
    });
    player.send(report).await;
    // Selecting the player already told what it played: nothing.
    let message = loop {
        let message = speaker.next().await;
        if message["playback"]["state"] == "playing" {
            break message;
        }
    };
    assert_eq!(message["playback"]["volume"], 0.4);
    assert_eq!(message["playback"]["act_id"], Value::Null);
}

#[tokio::test]
async fn each_role_reads_what_plays_as_far_as_it_may() {
    let app = app().await;
    let admin = app.create_admin().await;
    let mut viewers = vec![];
    for role in Role::ALL {
        // May read the song and its position; may read the volume.
        let (reads, volume) = match role {
            Role::MusicControl | Role::Organizer | Role::SystemAdmin => (true, true),
            Role::MusicCheck | Role::JuryLead | Role::Moderation | Role::Photographer => {
                (true, false)
            }
            Role::Support | Role::Treasurer | Role::CheckIn => (false, false),
        };
        let name = json!(role).as_str().unwrap().to_owned();
        let user = app.create_user_with_roles(&name, &[&name]).await;
        let cookie = app.cookie_for(user);
        let ws = subscribe(&app, Some(&cookie), &[Topic::Playback]).await;
        viewers.push((name, cookie, ws, reads, volume));
    }
    let mut anonymous = subscribe(&app, None, &[Topic::Playback]).await;
    let mut control = music_control(&app, &admin).await;
    let act = ActId::new();

    control.send(local_playback(act, "paused", 12.5, 0.8)).await;

    for (role, cookie, ws, reads, volume) in &mut viewers {
        let volume = volume.then_some(0.8);
        // The event first: it says the report has arrived.
        if *reads {
            assert_eq!(
                ws.next().await,
                playback(act, "paused", 12.5, volume),
                "{role}"
            );
            let response = app.get("/api/query/get_playback", Some(cookie)).await;
            assert_eq!(response.status, StatusCode::OK, "{role}");
            assert_eq!(response.body["act_id"], json!(act), "{role}");
            assert_eq!(response.body["volume"], json!(volume), "{role}");
        } else {
            let response = app.get("/api/query/get_playback", Some(cookie)).await;
            assert_eq!(response.status, StatusCode::FORBIDDEN, "{role}");
        }
    }
    let response = app.get("/api/query/get_playback", None).await;
    assert_eq!(response.status, StatusCode::UNAUTHORIZED);
    app.live.publish(Event::Resync);
    for (role, _, ws, reads, _) in &mut viewers {
        assert_eq!(
            ws.next().await,
            json!({ "type": "resync" }),
            "{role} {reads}"
        );
    }
    assert_eq!(anonymous.next().await, json!({ "type": "resync" }));
}

#[tokio::test]
async fn a_role_changed_on_an_open_socket_changes_what_it_reads() {
    let app = app().await;
    let admin = app.create_admin().await;
    let max = app.create_user_with_roles("Max", &["moderation"]).await;
    let cookie = app.cookie_for(max);
    let mut ws = subscribe(&app, Some(&cookie), &[Topic::Playback]).await;
    let mut control = music_control(&app, &admin).await;
    let act = ActId::new();
    let volume = async |position: f64, control: &mut Ws| {
        control
            .send(local_playback(act, "paused", position, 0.8))
            .await;
    };

    volume(1.0, &mut control).await;
    assert_eq!(ws.next().await, playback(act, "paused", 1.0, None));

    set_roles(&app, &admin, max, &["music_control"]).await;
    volume(2.0, &mut control).await;
    assert_eq!(ws.next().await, playback(act, "paused", 2.0, Some(0.8)));

    set_roles(&app, &admin, max, &[]).await;
    volume(3.0, &mut control).await;
    // Only a `resync` reaches the socket now.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while app.get("/api/query/get_playback", Some(&admin)).await.body["position"] != 3.0 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "no report within 5 s"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    app.live.publish(Event::Resync);
    assert_eq!(ws.next().await, json!({ "type": "resync" }));
    let response = app.get("/api/query/get_playback", Some(&cookie)).await;
    assert_eq!(response.status, StatusCode::FORBIDDEN);
}

async fn break_table(app: &TestApp, table: &str) {
    let rename = format!("ALTER TABLE {table} RENAME TO {table}_gone");
    sqlx::query(sqlx::AssertSqlSafe(rename))
        .execute(&app.db)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_failed_access_lookup_sends_a_resync_instead_of_the_change() {
    let app = app().await;
    let admin = app.create_admin().await;
    let max = app.create_user("Max", false).await;
    let mut anonymous = subscribe(&app, None, &[Topic::Timeplan]).await;
    let mut control = subscribe(&app, Some(&admin), &[Topic::Playback]).await;
    let mut own = subscribe(&app, Some(&app.cookie_for(max)), &[Topic::User(max)]).await;
    break_table(&app, "competition").await;
    break_table(&app, "user_roles").await;

    app.live.publish(Topic::Timeplan);
    app.live.publish(Topic::User(max));
    app.live.publish(Event::Playback(Playback {
        act_id: None,
        original: false,
        state: PlaybackState::Idle,
        position: 0.0,
        duration: None,
        volume: None,
    }));

    assert_eq!(control.next().await, json!({ "type": "resync" }));
    assert_eq!(anonymous.next().await, json!({ "type": "resync" }));
    assert_eq!(own.next().await, json!({ "type": "resync" }));
}

#[tokio::test]
async fn an_idle_socket_gets_heartbeats() {
    let app = app().await;
    let mut ws = subscribe(&app, None, &[Topic::Timeplan]).await;

    tokio::time::pause();
    tokio::time::advance(PING_EVERY).await;
    tokio::time::resume();

    assert_eq!(ws.next().await, json!({ "type": "heartbeat" }));
}
