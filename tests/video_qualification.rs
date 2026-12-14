//! Integration tests for the event's video qualification settings (#415,
//! ADR 0030): mode, form source, contacts, deadline, Nextcloud profiles and
//! share roots with write-only secrets.

mod common;

use axum::http::StatusCode;
use common::{TestApp, TestResponse};
use serde_json::{Value, json};

const GET: &str = "/api/query/get_video_qualification_settings";

async fn settings(app: &TestApp, cookie: &str) -> Value {
    let response = app.get(GET, Some(cookie)).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    response.body
}

fn off() -> Value {
    json!({
        "mode": "off",
        "form_source": null,
        "form_url": null,
        "instructions": "",
        "event_contacts": [],
        "state_representatives": [],
        "eligible_act_types": [],
        "deadline": null,
    })
}

async fn edit(app: &TestApp, cookie: &str, settings: Value) -> TestResponse {
    app.post(
        "/api/command/edit_video_qualification_settings",
        json!({ "settings": settings }),
        Some(cookie),
    )
    .await
}

async fn post(app: &TestApp, cookie: &str, path: &str, body: Value) -> TestResponse {
    app.post(path, body, Some(cookie)).await
}

#[tokio::test]
async fn new_events_are_off_without_a_form_source() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    let body = settings(&app, &admin).await;
    assert_eq!(body["settings"], off());
    assert_eq!(body["uploaded_form_present"], false);
    assert_eq!(body["nextcloud_profiles"], json!([]));
    assert_eq!(body["share_roots"], json!([]));
}

#[tokio::test]
async fn only_admins_read_and_edit_the_settings() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let user = app
        .create_user_with_roles("Max Müller", &["treasurer"])
        .await;
    let cookie = app.cookie_for(user);
    assert_eq!(
        app.get(GET, Some(&cookie)).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        edit(&app, &cookie, off()).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        post(
            &app,
            &cookie,
            "/api/command/save_nextcloud_profile",
            json!({})
        )
        .await
        .status,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn every_mode_but_off_needs_a_form_source_and_never_falls_back() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    for mode in ["link_to_form", "link_tracking", "on", "on_without_rep_mail"] {
        let mut s = off();
        s["mode"] = json!(mode);
        let response = edit(&app, &admin, s).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{mode}");
    }
    // A custom source needs a usable URL, an uploaded one a PDF.
    let mut custom = off();
    custom["mode"] = json!("on");
    custom["form_source"] = json!("custom");
    assert_eq!(
        edit(&app, &admin, custom.clone()).await.status,
        StatusCode::BAD_REQUEST
    );
    let mut uploaded = off();
    uploaded["mode"] = json!("on");
    uploaded["form_source"] = json!("uploaded");
    assert_eq!(
        edit(&app, &admin, uploaded).await.status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(settings(&app, &admin).await["settings"], off());

    // The database enforces the rule too, whatever the handler does.
    let bare = sqlx::query("UPDATE video_qualification_settings SET mode = 'on'")
        .execute(&app.db)
        .await;
    assert!(bare.is_err());
}

#[tokio::test]
async fn settings_round_trip_and_a_downgrade_keeps_them() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    let full = json!({
        "mode": "on",
        "form_source": "custom",
        "form_url": "https://example.org/antrag.pdf",
        "instructions": "Video bis zum Stichtag einreichen.",
        "event_contacts": [{ "name": "Max Müller", "email": "event@example.org" }],
        "state_representatives": [
            { "name": "Erika Beispiel", "email": "erika@example.org" },
            { "name": "Lena Schmitz", "email": "lena@example.org" },
        ],
        "eligible_act_types": ["single", "pair"],
        "deadline": "2027-04-30T23:59:59+02:00",
    });
    let response = edit(&app, &admin, full.clone()).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert_eq!(settings(&app, &admin).await["settings"], full);

    let mut downgraded = full.clone();
    downgraded["mode"] = json!("off");
    assert_eq!(
        edit(&app, &admin, downgraded.clone()).await.status,
        StatusCode::OK
    );
    assert_eq!(settings(&app, &admin).await["settings"], downgraded);

    // Every contact needs a name and a valid address, each address once
    // per list; rows left completely empty are dropped.
    for state_representatives in [
        json!([{ "name": "Erika Beispiel", "email": "not a mail" }]),
        json!([{ "name": "", "email": "erika@example.org" }]),
        json!([
            { "name": "Erika Beispiel", "email": "erika@example.org" },
            { "name": "Erika B.", "email": "Erika@example.org" },
        ]),
    ] {
        let mut bad = full.clone();
        bad["state_representatives"] = state_representatives.clone();
        let response = edit(&app, &admin, bad).await;
        assert_eq!(
            response.status,
            StatusCode::BAD_REQUEST,
            "{state_representatives}"
        );
    }
    // Any address the mailer can send to is fine, even without a dot in the
    // domain (e.g. an intranet host).
    let mut intranet = full.clone();
    intranet["state_representatives"] =
        json!([{ "name": "Erika Beispiel", "email": "erika@verband" }]);
    assert_eq!(edit(&app, &admin, intranet).await.status, StatusCode::OK);
    let mut blank_row = full.clone();
    blank_row["state_representatives"] = json!([
        { "name": "Erika Beispiel", "email": "erika@example.org" },
        { "name": " ", "email": "" },
    ]);
    assert_eq!(edit(&app, &admin, blank_row).await.status, StatusCode::OK);
    assert_eq!(
        settings(&app, &admin).await["settings"]["state_representatives"],
        json!([{ "name": "Erika Beispiel", "email": "erika@example.org" }])
    );

    // The database enforces names, addresses and their uniqueness too.
    let id = uuid::Uuid::now_v7();
    let empty_name = sqlx::query(
        "INSERT INTO video_contacts (id, role, name, email) VALUES (?, 'event', '', 'x@example.org')",
    )
    .bind(id)
    .execute(&app.db)
    .await;
    assert!(empty_name.is_err());
    let twice = sqlx::query(
        "INSERT INTO video_contacts (id, role, name, email) VALUES (?, 'state_representative', 'Erika', 'erika@example.org')",
    )
    .bind(id)
    .execute(&app.db)
    .await;
    assert!(twice.is_err());
}

#[tokio::test]
async fn an_uploaded_pdf_can_be_chosen_as_the_source() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    let not_pdf = app
        .post_file(
            "/api/command/set_video_form_pdf",
            "form.pdf",
            b"hello",
            Some(&admin),
        )
        .await;
    assert_eq!(not_pdf.status, StatusCode::BAD_REQUEST);

    let pdf = app
        .post_file(
            "/api/command/set_video_form_pdf",
            "form.pdf",
            b"%PDF-1.7 form",
            Some(&admin),
        )
        .await;
    assert_eq!(pdf.status, StatusCode::OK, "{:?}", pdf.body);
    let body = settings(&app, &admin).await;
    assert_eq!(body["uploaded_form_present"], true);
    let files: Vec<_> = std::fs::read_dir(app.data_path().join("video_forms"))
        .unwrap()
        .collect();
    assert_eq!(files.len(), 1);

    let mut chosen = off();
    chosen["mode"] = json!("link_to_form");
    chosen["form_source"] = json!("uploaded");
    assert_eq!(edit(&app, &admin, chosen).await.status, StatusCode::OK);

    // A second upload replaces the file.
    app.post_file(
        "/api/command/set_video_form_pdf",
        "form.pdf",
        b"%PDF-1.7 newer",
        Some(&admin),
    )
    .await;
    let files = std::fs::read_dir(app.data_path().join("video_forms"))
        .unwrap()
        .count();
    assert_eq!(files, 1);
}

#[tokio::test]
async fn bundled_and_official_sources_need_nothing_else() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    for source in ["bundled", "official"] {
        let mut s = off();
        s["mode"] = json!("link_tracking");
        s["form_source"] = json!(source);
        assert_eq!(
            edit(&app, &admin, s).await.status,
            StatusCode::OK,
            "{source}"
        );
    }
    assert!(
        settings(&app, &admin).await["official_form_url"]
            .as_str()
            .unwrap()
            .starts_with("https://")
    );
}

fn profile(name: &str, password: Option<&str>) -> Value {
    json!({
        "name": name,
        "instance_url": "https://cloud.example.org/",
        "username": "reader",
        "app_password": password,
    })
}

async fn stored_profile_password(app: &TestApp) -> String {
    sqlx::query_scalar("SELECT app_password FROM nextcloud_profiles")
        .fetch_one(&app.db)
        .await
        .unwrap()
}

#[tokio::test]
async fn profile_passwords_are_write_only() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    let missing = post(
        &app,
        &admin,
        "/api/command/save_nextcloud_profile",
        profile("Verband", None),
    )
    .await;
    assert_eq!(missing.status, StatusCode::BAD_REQUEST);

    let created = post(
        &app,
        &admin,
        "/api/command/save_nextcloud_profile",
        profile("Verband", Some("geheim-123")),
    )
    .await;
    assert_eq!(created.status, StatusCode::OK, "{:?}", created.body);
    let id = created.body["id"].clone();

    let listed = settings(&app, &admin).await;
    assert!(!listed.to_string().contains("geheim-123"));
    assert_eq!(listed["nextcloud_profiles"][0]["name"], "Verband");
    assert_eq!(
        listed["nextcloud_profiles"][0]["instance_url"],
        "https://cloud.example.org"
    );

    // Without a password the stored one stays; with one it is replaced.
    let mut renamed = profile("Landesverband", None);
    renamed["id"] = id.clone();
    assert_eq!(
        post(
            &app,
            &admin,
            "/api/command/save_nextcloud_profile",
            renamed.clone()
        )
        .await
        .status,
        StatusCode::OK
    );
    assert_eq!(stored_profile_password(&app).await, "geheim-123");
    renamed["app_password"] = json!("neu-456");
    post(&app, &admin, "/api/command/save_nextcloud_profile", renamed).await;
    assert_eq!(stored_profile_password(&app).await, "neu-456");

    let clash = post(
        &app,
        &admin,
        "/api/command/save_nextcloud_profile",
        profile("Landesverband", Some("x")),
    )
    .await;
    assert_eq!(clash.status, StatusCode::CONFLICT);
    let bad_url = post(
        &app,
        &admin,
        "/api/command/save_nextcloud_profile",
        json!({ "name": "A", "instance_url": "ftp://x", "username": "u", "app_password": "p" }),
    )
    .await;
    assert_eq!(bad_url.status, StatusCode::BAD_REQUEST);
}

fn share(profile_id: Option<&Value>, folder: Option<&str>) -> Value {
    json!({
        "instance_url": "https://cloud.example.org",
        "share_token": "AbC123",
        "password": "share-secret",
        "profile_id": profile_id,
        "folder_path": folder,
    })
}

#[tokio::test]
async fn share_roots_hide_their_password_and_map_to_a_profile_folder() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    let profile = post(
        &app,
        &admin,
        "/api/command/save_nextcloud_profile",
        profile("Verband", Some("pw")),
    )
    .await;
    let profile_id = profile.body["id"].clone();

    // Profile and folder go together, in the handler and in the database.
    let half = post(
        &app,
        &admin,
        "/api/command/save_video_share_root",
        share(Some(&profile_id), None),
    )
    .await;
    assert_eq!(half.status, StatusCode::BAD_REQUEST);
    let half = post(
        &app,
        &admin,
        "/api/command/save_video_share_root",
        share(None, Some("Videos")),
    )
    .await;
    assert_eq!(half.status, StatusCode::BAD_REQUEST);
    let direct = sqlx::query(
        "INSERT INTO video_share_roots (id, instance_url, share_token, folder_path)
        VALUES (x'01', 'https://a.example.org', 't', 'Videos')",
    )
    .execute(&app.db)
    .await;
    assert!(direct.is_err());

    let created = post(
        &app,
        &admin,
        "/api/command/save_video_share_root",
        share(Some(&profile_id), Some("Videos/2027")),
    )
    .await;
    assert_eq!(created.status, StatusCode::OK, "{:?}", created.body);
    let listed = settings(&app, &admin).await;
    assert!(!listed.to_string().contains("share-secret"));
    assert_eq!(listed["share_roots"][0]["has_password"], true);
    assert_eq!(listed["share_roots"][0]["folder_path"], "Videos/2027");

    let again = post(
        &app,
        &admin,
        "/api/command/save_video_share_root",
        share(None, None),
    )
    .await;
    assert_eq!(again.status, StatusCode::CONFLICT);

    // A profile in use can't be deleted; after the entry is gone it can.
    let in_use = post(
        &app,
        &admin,
        "/api/command/delete_nextcloud_profile",
        json!({ "id": profile_id }),
    )
    .await;
    assert_eq!(in_use.status, StatusCode::CONFLICT);
    let root_id = created.body["id"].clone();
    // Keep the password on edit, clear it on request.
    let mut edited = share(None, None);
    edited["id"] = root_id.clone();
    edited["password"] = Value::Null;
    post(
        &app,
        &admin,
        "/api/command/save_video_share_root",
        edited.clone(),
    )
    .await;
    let password: Option<String> = sqlx::query_scalar("SELECT password FROM video_share_roots")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(password.as_deref(), Some("share-secret"));
    edited["clear_password"] = json!(true);
    post(&app, &admin, "/api/command/save_video_share_root", edited).await;
    assert_eq!(
        settings(&app, &admin).await["share_roots"][0]["has_password"],
        false
    );

    let deleted = post(
        &app,
        &admin,
        "/api/command/delete_video_share_root",
        json!({ "id": root_id }),
    )
    .await;
    assert_eq!(deleted.status, StatusCode::OK);
    let deleted = post(
        &app,
        &admin,
        "/api/command/delete_nextcloud_profile",
        json!({ "id": profile_id }),
    )
    .await;
    assert_eq!(deleted.status, StatusCode::OK);
    assert_eq!(
        settings(&app, &admin).await["nextcloud_profiles"],
        json!([])
    );
}

#[tokio::test]
async fn secrets_stay_out_of_the_competition_export() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    post(
        &app,
        &admin,
        "/api/command/save_nextcloud_profile",
        profile("Verband", Some("geheim-123")),
    )
    .await;
    let export = app.get("/api/query/export_competition", Some(&admin)).await;
    assert_eq!(export.status, StatusCode::OK);
    assert!(!export.body.to_string().contains("geheim-123"));
}
