//! Integration tests for the event's video qualification settings (#415,
//! ADR 0030): enabled, submission, tracking, form source, contacts, deadline, Nextcloud profiles and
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
        "enabled": false,
        "submission": "upload_auto_mail",
        "club_tracking": false,
        "form_source": null,
        "form_url": null,
        "instructions": "",
        "event_contacts": [],
        "federation_representatives": [],
        "federation_representative_groups": [],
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
async fn new_events_are_disabled_and_link_the_official_form() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    let body = settings(&app, &admin).await;
    let mut expected = off();
    expected["form_source"] = json!("official");
    assert_eq!(body["settings"], expected);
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
async fn an_enabled_video_qualification_needs_a_form_source_and_never_falls_back() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    for submission in ["club_mail", "upload_club_mail", "upload_auto_mail"] {
        let mut s = off();
        s["enabled"] = json!(true);
        s["submission"] = json!(submission);
        let response = edit(&app, &admin, s).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{submission}");
    }
    // A custom source needs a usable URL, an uploaded one a PDF.
    let mut custom = off();
    custom["enabled"] = json!(true);
    custom["form_source"] = json!("custom");
    assert_eq!(
        edit(&app, &admin, custom.clone()).await.status,
        StatusCode::BAD_REQUEST
    );
    let mut uploaded = off();
    uploaded["enabled"] = json!(true);
    uploaded["form_source"] = json!("uploaded");
    assert_eq!(
        edit(&app, &admin, uploaded).await.status,
        StatusCode::BAD_REQUEST
    );
    // Nothing was stored: still the new event's settings.
    let mut unchanged = off();
    unchanged["form_source"] = json!("official");
    assert_eq!(settings(&app, &admin).await["settings"], unchanged);

    // The database enforces the rule too, whatever the handler does.
    let bare =
        sqlx::query("UPDATE video_qualification_settings SET enabled = 1, form_source = NULL")
            .execute(&app.db)
            .await;
    assert!(bare.is_err());
}

#[tokio::test]
async fn settings_round_trip_and_a_downgrade_keeps_them() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    let full = json!({
        "enabled": true,
        "submission": "upload_club_mail",
        "club_tracking": true,
        "form_source": "custom",
        "form_url": "https://example.org/antrag.pdf",
        "instructions": "Video bis zum Stichtag einreichen.",
        "event_contacts": [{ "name": "Max Müller", "email": "event@example.org" }],
        "federation_representatives": [
            { "name": "Erika Beispiel", "email": "erika@example.org", "label": "Landesverband Nord" },
            { "name": "Lena Schmitz", "email": "lena@example.org", "label": "" },
        ],
        "federation_representative_groups": [],
        "eligible_act_types": ["single", "pair"],
        "deadline": "2027-04-30T23:59:59+02:00",
    });
    let response = edit(&app, &admin, full.clone()).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert_eq!(settings(&app, &admin).await["settings"], full);

    let mut downgraded = full.clone();
    downgraded["enabled"] = json!(false);
    assert_eq!(
        edit(&app, &admin, downgraded.clone()).await.status,
        StatusCode::OK
    );
    assert_eq!(settings(&app, &admin).await["settings"], downgraded);

    // Every contact needs a name and a valid address, each address once
    // per list; rows left completely empty are dropped.
    for federation_representatives in [
        json!([{ "name": "Erika Beispiel", "email": "not a mail" }]),
        json!([{ "name": "", "email": "erika@example.org" }]),
        json!([
            { "name": "Erika Beispiel", "email": "erika@example.org" },
            { "name": "Erika B.", "email": "Erika@example.org" },
        ]),
    ] {
        let mut bad = full.clone();
        bad["federation_representatives"] = federation_representatives.clone();
        let response = edit(&app, &admin, bad).await;
        assert_eq!(
            response.status,
            StatusCode::BAD_REQUEST,
            "{federation_representatives}"
        );
    }
    // Any address the mailer can send to is fine, even without a dot in the
    // domain (e.g. an intranet host).
    let mut intranet = full.clone();
    intranet["federation_representatives"] =
        json!([{ "name": "Erika Beispiel", "email": "erika@verband" }]);
    assert_eq!(edit(&app, &admin, intranet).await.status, StatusCode::OK);
    let mut blank_row = full.clone();
    blank_row["federation_representatives"] = json!([
        { "name": "Erika Beispiel", "email": "erika@example.org" },
        { "name": " ", "email": "", "label": " " },
    ]);
    assert_eq!(edit(&app, &admin, blank_row).await.status, StatusCode::OK);
    assert_eq!(
        settings(&app, &admin).await["settings"]["federation_representatives"],
        json!([{ "name": "Erika Beispiel", "email": "erika@example.org", "label": "" }])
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
        "INSERT INTO video_contacts (id, role, name, email) VALUES (?, 'federation_representative', 'Erika', 'erika@example.org')",
    )
    .bind(id)
    .execute(&app.db)
    .await;
    assert!(twice.is_err());
    // Only representatives carry a label.
    let labelled_event = sqlx::query(
        "INSERT INTO video_contacts (id, role, name, email, label) VALUES (?, 'event', 'Max', 'max@example.org', 'Verband')",
    )
    .bind(uuid::Uuid::now_v7())
    .execute(&app.db)
    .await;
    assert!(labelled_event.is_err());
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
    let none = app.get_raw("/api/video-form/uploaded", &[]).await;
    assert_eq!(none.status, StatusCode::NOT_FOUND);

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
    chosen["enabled"] = json!(true);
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
    // Anyone can open the uploaded form, without logging in.
    let served = app.get_raw("/api/video-form/uploaded", &[]).await;
    assert_eq!(served.status, StatusCode::OK);
    assert_eq!(served.headers["content-type"], "application/pdf");
    assert_eq!(served.bytes, b"%PDF-1.7 newer");
}

#[tokio::test]
async fn the_bundled_form_is_served_to_anyone() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let served = app.get_raw("/api/video-form/bundled", &[]).await;
    assert_eq!(served.status, StatusCode::OK);
    assert_eq!(served.headers["content-type"], "application/pdf");
    assert!(served.bytes.starts_with(b"%PDF"));
}

#[tokio::test]
async fn the_events_contact_stands_in_while_no_event_contact_is_set() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    sqlx::query("UPDATE competition SET name = 'Cup 2027', contact_email = NULL")
        .execute(&app.db)
        .await
        .unwrap();
    assert_eq!(
        settings(&app, &admin).await["default_event_contact"],
        Value::Null
    );

    sqlx::query("UPDATE competition SET contact_email = 'orga@example.org'")
        .execute(&app.db)
        .await
        .unwrap();
    // Always as the competition is now, never stored.
    assert_eq!(
        settings(&app, &admin).await["default_event_contact"],
        json!({ "name": "Veranstalter: Cup 2027", "email": "orga@example.org" })
    );
    assert_eq!(
        settings(&app, &admin).await["settings"]["event_contacts"],
        json!([])
    );
}

#[tokio::test]
async fn an_empty_deadline_means_12_hours_before_the_event_starts() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    sqlx::query("UPDATE competition SET start_date = '2027-06-05'")
        .execute(&app.db)
        .await
        .unwrap();
    sqlx::query("DELETE FROM timeplan")
        .execute(&app.db)
        .await
        .unwrap();
    let body = settings(&app, &admin).await;
    assert_eq!(body["settings"]["deadline"], Value::Null);
    // Without a timeplan the event starts at midnight of its first day, in
    // German time (summer time here: 00:00+02:00).
    assert_eq!(body["default_deadline"], "2027-06-04T10:00:00Z");

    // With one, it starts with the first entry; always as it is now.
    sqlx::query(
        "INSERT INTO timeplan (earliest_start_time, duration_seconds, label, position, info_board_state_id)
        SELECT column1, column2, column3, column4, (SELECT id FROM info_board_states WHERE name = 'Nur Uhr')
        FROM (VALUES ('2027-06-05T09:30:00+02:00', 600, 'Begrüßung', 0),
               ('2027-06-05T08:00:00+02:00', 600, 'Später einsortiert', 1))",
    )
    .execute(&app.db)
    .await
    .unwrap();
    let body = settings(&app, &admin).await;
    assert_eq!(body["default_deadline"], "2027-06-04T19:30:00Z");
}

async fn kept(app: &TestApp, cookie: &str) -> Value {
    let response = app
        .get("/api/query/get_federation_representatives", Some(cookie))
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    response.body
}

/// The id of the entry of `list` whose `field` is `value`.
fn id_of(list: &Value, field: &str, value: &str) -> Value {
    list.as_array()
        .unwrap()
        .iter()
        .find(|e| e[field] == value)
        .unwrap_or_else(|| panic!("no {field} {value}"))["id"]
        .clone()
}

#[tokio::test]
async fn system_admins_keep_representatives_and_groups_that_events_reference() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    let organizer = app
        .create_user_with_roles("Max Müller", &["organizer"])
        .await;
    let organizer = app.cookie_for(organizer);

    // A new database has none; the setup can add the official form's
    // contacts as the group Deutschland.
    let body = kept(&app, &organizer).await;
    assert_eq!(body["representatives"], json!([]));
    assert_eq!(body["groups"], json!([]));
    // The presets can still be imported later, by system admins only.
    assert!(
        body["presets"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "Deutschland")
    );
    let import = "/api/command/import_federation_representative_preset";
    let germany_preset = json!({ "name": "Deutschland" });
    assert_eq!(
        post(&app, &organizer, import, germany_preset.clone())
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        post(&app, &admin, import, germany_preset.clone())
            .await
            .status,
        StatusCode::OK
    );
    // Importing again changes nothing; unknown presets don't exist.
    assert_eq!(
        post(&app, &admin, import, germany_preset).await.status,
        StatusCode::OK
    );
    assert_eq!(
        post(&app, &admin, import, json!({ "name": "Atlantis" }))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    let body = kept(&app, &organizer).await;
    assert_eq!(body["representatives"].as_array().unwrap().len(), 3);
    assert!(
        body["representatives"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["label"] != "")
    );
    let germany = id_of(&body["groups"], "name", "Deutschland");
    assert_eq!(body["groups"][0]["members"].as_array().unwrap().len(), 3);

    // Organizers use them but can't change them.
    let save_person = "/api/command/save_federation_representative";
    let erika = json!({ "id": null, "name": "Erika Beispiel", "email": "erika@example.org", "label": "Landesverband Nord" });
    assert_eq!(
        post(&app, &organizer, save_person, erika.clone())
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    let created = post(&app, &admin, save_person, erika.clone()).await;
    assert_eq!(created.status, StatusCode::OK, "{:?}", created.body);
    let erika_id = created.body["id"].clone();
    // Each address once; a person needs a name and a valid address.
    let same_address =
        json!({ "id": null, "name": "E. B.", "email": "ERIKA@example.org", "label": "" });
    assert_eq!(
        post(&app, &admin, save_person, same_address).await.status,
        StatusCode::CONFLICT
    );
    for (name, email) in [("", "lena@example.org"), ("Lena", "keine-adresse")] {
        let body = json!({ "id": null, "name": name, "email": email, "label": "" });
        assert_eq!(
            post(&app, &admin, save_person, body).await.status,
            StatusCode::BAD_REQUEST,
            "{name} {email}"
        );
    }

    // One person can be in several groups.
    let save_group = "/api/command/save_federation_representative_group";
    let nord = json!({ "id": null, "name": "Nord", "members": [erika_id, erika_id] });
    assert_eq!(
        post(&app, &organizer, save_group, nord.clone())
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    let created = post(&app, &admin, save_group, nord.clone()).await;
    assert_eq!(created.status, StatusCode::OK, "{:?}", created.body);
    let nord_id = created.body["id"].clone();
    let mut members = kept(&app, &admin).await["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["name"] == "Deutschland")
        .unwrap()["members"]
        .clone();
    members.as_array_mut().unwrap().push(erika_id.clone());
    let germany_with_erika = json!({ "id": germany, "name": "Deutschland", "members": members });
    assert_eq!(
        post(&app, &admin, save_group, germany_with_erika)
            .await
            .status,
        StatusCode::OK
    );
    let body = kept(&app, &admin).await;
    for group in body["groups"].as_array().unwrap() {
        assert!(
            group["members"].as_array().unwrap().contains(&erika_id),
            "{group}"
        );
    }
    // Group names are unique and needed; members must exist.
    assert_eq!(
        post(&app, &admin, save_group, nord.clone()).await.status,
        StatusCode::CONFLICT
    );
    let unnamed = json!({ "id": null, "name": " ", "members": [] });
    assert_eq!(
        post(&app, &admin, save_group, unnamed).await.status,
        StatusCode::BAD_REQUEST
    );
    let stranger = json!({ "id": nord_id, "name": "Nord", "members": [uuid::Uuid::now_v7()] });
    assert_eq!(
        post(&app, &admin, save_group, stranger).await.status,
        StatusCode::BAD_REQUEST
    );

    // The event references groups; unknown ones are refused.
    let mut using = off();
    using["federation_representative_groups"] = json!([germany, nord_id, nord_id]);
    let response = edit(&app, &organizer, using).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let referenced =
        &settings(&app, &organizer).await["settings"]["federation_representative_groups"];
    assert_eq!(referenced.as_array().unwrap().len(), 2);
    let mut unknown = off();
    unknown["federation_representative_groups"] = json!([uuid::Uuid::now_v7()]);
    assert_eq!(
        edit(&app, &organizer, unknown).await.status,
        StatusCode::BAD_REQUEST
    );

    // Deleting a person takes them out of every group.
    let delete_person = "/api/command/delete_federation_representative";
    let body = json!({ "id": erika_id });
    assert_eq!(
        post(&app, &organizer, delete_person, body.clone())
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        post(&app, &admin, delete_person, body).await.status,
        StatusCode::OK
    );
    let body = kept(&app, &admin).await;
    assert_eq!(body["representatives"].as_array().unwrap().len(), 3);
    for group in body["groups"].as_array().unwrap() {
        assert!(
            !group["members"].as_array().unwrap().contains(&erika_id),
            "{group}"
        );
    }

    // A group in use can't be deleted; once it's no longer used, it can.
    let delete_group = "/api/command/delete_federation_representative_group";
    let body = json!({ "id": nord_id });
    assert_eq!(
        post(&app, &organizer, delete_group, body.clone())
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        post(&app, &admin, delete_group, body.clone()).await.status,
        StatusCode::CONFLICT
    );
    assert_eq!(edit(&app, &organizer, off()).await.status, StatusCode::OK);
    assert_eq!(
        post(&app, &admin, delete_group, body.clone()).await.status,
        StatusCode::OK
    );
    assert_eq!(
        post(&app, &admin, delete_group, body).await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn bundled_and_official_sources_need_nothing_else() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    for source in ["bundled", "official"] {
        let mut s = off();
        s["enabled"] = json!(true);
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
        "scope": "event",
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
        json!({ "scope": "event", "name": "A", "instance_url": "ftp://x", "username": "u", "app_password": "p" }),
    )
    .await;
    assert_eq!(bad_url.status, StatusCode::BAD_REQUEST);
}

fn share(profile_id: Option<&Value>, folder: Option<&str>) -> Value {
    json!({
        "scope": "event",
        "share_link": "https://cloud.example.org/s/AbC123",
        "password": "share-secret",
        "profile_id": profile_id,
        "folder_path": folder,
    })
}

#[tokio::test]
async fn a_share_root_takes_one_link_the_server_splits() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    let save = "/api/command/save_video_share_root";
    let mut body = share(None, None);
    body["share_link"] = json!(" https://cloud.example.org/index.php/s/AbC123/ ");
    let created = post(&app, &admin, save, body.clone()).await;
    assert_eq!(created.status, StatusCode::OK, "{:?}", created.body);
    let root = settings(&app, &admin).await["share_roots"][0].clone();
    assert_eq!(root["instance_url"], "https://cloud.example.org");
    assert_eq!(root["share_token"], "AbC123");

    body["id"] = created.body["id"].clone();
    body["share_link"] = json!("https://cloud.example.org/index.html");
    let bad = post(&app, &admin, save, body).await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    assert!(
        bad.body["message"].as_str().unwrap().contains("Freigabe"),
        "{:?}",
        bad.body
    );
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
        json!({ "scope": "event", "id": profile_id }),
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
        json!({ "scope": "event", "id": root_id }),
    )
    .await;
    assert_eq!(deleted.status, StatusCode::OK);
    let deleted = post(
        &app,
        &admin,
        "/api/command/delete_nextcloud_profile",
        json!({ "scope": "event", "id": profile_id }),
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

fn with_scope(mut body: Value, scope: &str) -> Value {
    body["scope"] = json!(scope);
    body
}

#[tokio::test]
async fn system_entries_need_the_system_admin_and_events_cannot_change_them() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    let organizer = app.create_organizer().await;
    let save_profile = "/api/command/save_nextcloud_profile";

    // An organizer keeps event entries only.
    let denied = post(
        &app,
        &organizer,
        save_profile,
        with_scope(profile("Verband", Some("pw")), "system"),
    )
    .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    let denied = post(
        &app,
        &organizer,
        "/api/command/save_video_share_root",
        with_scope(share(None, None), "system"),
    )
    .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);

    let system = post(
        &app,
        &admin,
        save_profile,
        with_scope(profile("Verband", Some("system-secret")), "system"),
    )
    .await;
    assert_eq!(system.status, StatusCode::OK, "{:?}", system.body);
    let system_id = system.body["id"].clone();
    // The same name is free at event level: names are unique per scope.
    let event = post(
        &app,
        &organizer,
        save_profile,
        profile("Verband", Some("event-secret")),
    )
    .await;
    assert_eq!(event.status, StatusCode::OK, "{:?}", event.body);
    let clash = post(
        &app,
        &admin,
        save_profile,
        with_scope(profile("Verband", Some("x")), "system"),
    )
    .await;
    assert_eq!(clash.status, StatusCode::CONFLICT);

    // The event sees both, with the scope and never a secret.
    let listed = settings(&app, &organizer).await;
    assert!(!listed.to_string().contains("system-secret"));
    assert!(!listed.to_string().contains("event-secret"));
    let scopes: Vec<_> = listed["nextcloud_profiles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["scope"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(scopes, ["event", "system"]);

    // The event can neither change nor delete a system entry, even by
    // claiming it is its own.
    let mut change = profile("Anders", None);
    change["id"] = system_id.clone();
    assert_eq!(
        post(&app, &organizer, save_profile, change).await.status,
        StatusCode::NOT_FOUND
    );
    let delete = |scope: &str| json!({ "scope": scope, "id": system_id });
    assert_eq!(
        post(
            &app,
            &organizer,
            "/api/command/delete_nextcloud_profile",
            delete("event")
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        post(
            &app,
            &organizer,
            "/api/command/delete_nextcloud_profile",
            delete("system")
        )
        .await
        .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        post(
            &app,
            &admin,
            "/api/command/delete_nextcloud_profile",
            delete("system")
        )
        .await
        .status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn share_roots_may_use_a_system_profile_but_a_system_root_only_a_system_one() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    let save_root = "/api/command/save_video_share_root";
    let system_profile = post(
        &app,
        &admin,
        "/api/command/save_nextcloud_profile",
        with_scope(profile("System", Some("pw")), "system"),
    )
    .await
    .body["id"]
        .clone();
    let event_profile = post(
        &app,
        &admin,
        "/api/command/save_nextcloud_profile",
        profile("Event", Some("pw")),
    )
    .await
    .body["id"]
        .clone();

    let event_root = post(
        &app,
        &admin,
        save_root,
        share(Some(&system_profile), Some("Videos")),
    )
    .await;
    assert_eq!(event_root.status, StatusCode::OK, "{:?}", event_root.body);
    let mut system_root = with_scope(share(Some(&event_profile), Some("Videos")), "system");
    system_root["share_link"] = json!("https://cloud.example.org/s/SysTok");
    assert_eq!(
        post(&app, &admin, save_root, system_root.clone())
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    system_root["profile_id"] = system_profile.clone();
    assert_eq!(
        post(&app, &admin, save_root, system_root).await.status,
        StatusCode::OK
    );

    // A system profile an event root uses can't be deleted.
    let in_use = post(
        &app,
        &admin,
        "/api/command/delete_nextcloud_profile",
        json!({ "scope": "system", "id": system_profile }),
    )
    .await;
    assert_eq!(in_use.status, StatusCode::CONFLICT);
    let roots = settings(&app, &admin).await["share_roots"].clone();
    let scopes: Vec<_> = roots
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["scope"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(scopes, ["event", "system"]);
    // The event sees that a system share exists, not its token.
    assert_eq!(roots[0]["share_token"], json!("AbC123"));
    assert_eq!(roots[1]["share_token"], Value::Null);
}
