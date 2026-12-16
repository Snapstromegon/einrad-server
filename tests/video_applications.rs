//! Integration tests for the video qualification applications of the clubs
//! and their review (#416): submission, tracking, eligibility, the deadline, write-only share
//! passwords, history and mails.

mod common;

use axum::http::StatusCode;
use common::{TestApp, TestResponse};
use serde_json::{Value, json};

const PDF: &[u8] = b"%PDF-1.7 application";
const SHARE: &str = "https://cloud.example.org/s/AbCdEf";

/// How the event takes applications: the submission and whether clubs track.
type Preset = (&'static str, bool);
/// The club mails the event itself, no PDF, no status.
const CLUB_MAIL: Preset = ("club_mail", false);
/// The club uploads the PDF and mails the event itself, with status.
const UPLOAD_CLUB_MAIL: Preset = ("upload_club_mail", true);
/// The app mails the representatives and contacts, with status.
const AUTO_MAIL: Preset = ("upload_auto_mail", true);
/// The app mails, but clubs see no status.
const AUTO_MAIL_UNTRACKED: Preset = ("upload_auto_mail", false);

fn settings(preset: Preset, deadline: Value) -> Value {
    json!({
        "enabled": true,
        "submission": preset.0,
        "club_tracking": preset.1,
        "form_source": "bundled",
        "form_url": null,
        "instructions": "Video bis zum Stichtag einreichen.",
        "event_contacts": [{ "name": "Max Müller", "email": "event@example.org" }],
        "federation_representatives": [
            { "name": "Erika Beispiel", "email": "reps@example.org", "label": "Verband" }
        ],
        "federation_representative_groups": [],
        "eligible_act_types": ["single"],
        "deadline": deadline,
    })
}

async fn set_preset(app: &TestApp, admin: &str, preset: Preset) {
    set_settings(app, admin, settings(preset, Value::Null)).await;
}

async fn disable(app: &TestApp, admin: &str) {
    let mut off = settings(AUTO_MAIL, Value::Null);
    off["enabled"] = json!(false);
    set_settings(app, admin, off).await;
}

async fn set_settings(app: &TestApp, admin: &str, settings: Value) {
    let response = app
        .post(
            "/api/command/edit_video_qualification_settings",
            json!({ "settings": settings }),
            Some(admin),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
}

/// An admin, a club owner and the club's single act, with `preset`.
async fn setup(app: &TestApp, preset: Preset) -> (String, String, String) {
    let admin = app.create_admin().await;
    set_preset(app, &admin, preset).await;
    let (club, club_id) = app.create_club_owner("Max Mueller", "RC Beispiel").await;
    let act = app.add_single_act(&club, club_id, "Anna").await;
    (admin, club, act.to_string())
}

async fn save(
    app: &TestApp,
    cookie: &str,
    act: &str,
    url: &str,
    password: Option<&str>,
    pdf: &[u8],
) -> TestResponse {
    let mut fields = vec![("act_id", act), ("video_url", url)];
    if let Some(password) = password {
        fields.push(("share_password", password));
    }
    app.post_file_with_fields(
        "/api/command/save_video_application",
        &fields,
        "antrag.pdf",
        pdf,
        Some(cookie),
    )
    .await
}

async fn view(app: &TestApp, cookie: &str, act: &str) -> TestResponse {
    app.get(
        &format!("/api/query/get_video_application?act_id={act}"),
        Some(cookie),
    )
    .await
}

/// The admin list's entry for `act`.
async fn listed(app: &TestApp, admin: &str, act: &str) -> Value {
    let list = app
        .get("/api/query/list_video_applications", Some(admin))
        .await;
    list.body["applications"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["act_id"] == act)
        .unwrap()
        .clone()
}

async fn review(
    app: &TestApp,
    admin: &str,
    act: &str,
    status: &str,
    note: &str,
    url: &str,
) -> TestResponse {
    app.post(
        "/api/command/decide_video_application",
        json!({ "act_id": act, "status": status, "public_note": note, "video_url": url }),
        Some(admin),
    )
    .await
}

/// Decides with the stored video URL unchanged.
async fn decide(app: &TestApp, admin: &str, act: &str, status: &str, note: &str) {
    let url = listed(app, admin, act).await["video_url"].clone();
    let response = review(app, admin, act, status, note, url.as_str().unwrap()).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
}

#[tokio::test]
async fn admins_correct_the_video_url_without_touching_the_decision() {
    let app = TestApp::with_mailpit(common::in_memory_migrated().await).await;
    let (admin, club, act) = setup(&app, AUTO_MAIL).await;
    let saved = save(&app, &club, &act, SHARE, Some("geheim-pw"), PDF).await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.body);
    decide(&app, &admin, &act, "confirmed", "Passt.").await;

    let bad = review(&app, &admin, &act, "confirmed", "Passt.", "kein link").await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);

    // A typo fixed: the status stays, the old share's password goes.
    let fixed = "https://cloud.example.org/s/Richtig";
    let response = review(&app, &admin, &act, "confirmed", "Passt.", fixed).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let entry = listed(&app, &admin, &act).await;
    assert_eq!(entry["video_url"], fixed);
    assert_eq!(entry["status"], "confirmed");
    assert_eq!(entry["has_password"], false);
    let last = entry["history"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(last["kind"], "url_corrected");
    assert_eq!(last["video_url"], fixed);

    // The club sees the corrected URL.
    let body = view(&app, &club, &act).await.body;
    assert_eq!(body["application"]["video_url"], fixed);
    assert_eq!(body["application"]["status"], "confirmed");
}

#[tokio::test]
async fn off_takes_no_new_club_actions_but_admins_still_review() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let (admin, club, act) = setup(&app, AUTO_MAIL).await;
    assert_eq!(
        save(&app, &club, &act, SHARE, None, b"").await.status,
        StatusCode::OK
    );
    disable(&app, &admin).await;

    let response = save(&app, &club, &act, "https://example.org/v2.mp4", None, b"").await;
    assert_eq!(response.status, StatusCode::FORBIDDEN);
    let body = view(&app, &club, &act).await.body;
    assert_eq!(body["enabled"], false);
    assert_eq!(body["can_edit"], false);
    assert_eq!(body["form"], Value::Null);
    // A downgrade removes nothing, and the review stays available.
    assert_eq!(body["application"]["video_url"], SHARE);
    let list = app
        .get("/api/query/list_video_applications", Some(&admin))
        .await;
    assert_eq!(list.body["applications"].as_array().unwrap().len(), 1);
    decide(&app, &admin, &act, "confirmed", "ok").await;
}

#[tokio::test]
async fn club_mail_stores_the_link_and_shows_the_form_only() {
    let app = TestApp::with_mailpit(common::in_memory_migrated().await).await;
    let (admin, club, act) = setup(&app, CLUB_MAIL).await;

    let response = save(&app, &club, &act, SHARE, Some("geheim-pw"), b"").await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let application = &response.body["application"];
    assert_eq!(application["video_url"], SHARE);
    assert_eq!(application["has_password"], true);
    // No status, PDF or history, and no mail.
    assert_eq!(application["status"], Value::Null);
    assert_eq!(application["history"], json!([]));
    assert_eq!(
        response.body["form"],
        json!({ "kind": "file", "url": "/api/video-form/bundled" })
    );
    assert_eq!(response.body["submission"], "club_mail");
    assert_eq!(response.body["club_tracking"], false);
    // The club sees who the contacts and representatives are, as lists.
    assert_eq!(
        response.body["event_contacts"],
        json!([{ "name": "Max Müller", "email": "event@example.org" }])
    );
    assert_eq!(
        response.body["federation_representatives"],
        json!([{ "name": "Erika Beispiel", "email": "reps@example.org", "label": "Verband" }])
    );
    assert_eq!(
        response.body["instructions"],
        "Video bis zum Stichtag einreichen."
    );
    assert_eq!(
        save(&app, &club, &act, SHARE, None, PDF).await.status,
        StatusCode::FORBIDDEN
    );
    assert!(app.mails().await.is_empty());

    let form = app.get_raw("/api/video-form/bundled", &[]).await;
    assert_eq!(form.status, StatusCode::OK);
    assert!(form.bytes.starts_with(b"%PDF"));
    // The password never comes back, to the club or the admin.
    let list = app
        .get("/api/query/list_video_applications", Some(&admin))
        .await;
    for json in [response.body.to_string(), list.body.to_string()] {
        assert!(!json.contains("geheim-pw"), "{json}");
    }
}

#[tokio::test]
async fn only_an_unmatched_nextcloud_share_keeps_a_password() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let (admin, club, act) = setup(&app, CLUB_MAIL).await;
    let hint = |url: &'static str| {
        let (app, club) = (&app, &club);
        async move {
            let response = app
                .get(
                    &format!(
                        "/api/query/get_video_url_hint?url={}",
                        url.replace('/', "%2F")
                    ),
                    Some(club),
                )
                .await;
            assert_eq!(response.status, StatusCode::OK);
            response.body["asks_for_password"].as_bool().unwrap()
        }
    };
    assert!(hint(SHARE).await);

    // An event share root with the token: matched, no prompt.
    let root = app
        .post(
            "/api/command/save_video_share_root",
            json!({
                "scope": "event",
                "instance_url": "https://cloud.example.org",
                "share_token": "AbCdEf",
                "password": "event-pw",
            }),
            Some(&admin),
        )
        .await;
    assert_eq!(root.status, StatusCode::OK, "{:?}", root.body);
    assert!(!hint(SHARE).await);
    assert!(hint("https://cloud.example.org/s/Other").await);
    assert!(!hint("https://example.org/video.mp4").await);
    // A system-level share root counts like an event one.
    let system = app
        .post(
            "/api/command/save_video_share_root",
            json!({
                "scope": "system",
                "instance_url": "https://cloud.example.org",
                "share_token": "SysTok",
            }),
            Some(&admin),
        )
        .await;
    assert_eq!(system.status, StatusCode::OK, "{:?}", system.body);
    assert!(!hint("https://cloud.example.org/s/SysTok").await);

    // The server decides: a password for a matched or generic URL is dropped.
    let matched = save(&app, &club, &act, SHARE, Some("club-pw"), b"").await;
    assert_eq!(matched.body["application"]["has_password"], false);
    assert_eq!(matched.body["application"]["asks_for_password"], false);
    let generic = save(
        &app,
        &club,
        &act,
        "https://example.org/v.mp4",
        Some("x"),
        b"",
    )
    .await;
    assert_eq!(generic.body["application"]["has_password"], false);
    let unmatched = save(
        &app,
        &club,
        &act,
        "https://cloud.example.org/s/Other",
        Some("pw"),
        b"",
    )
    .await;
    assert_eq!(unmatched.body["application"]["has_password"], true);
    assert_eq!(unmatched.body["application"]["asks_for_password"], true);
}

#[tokio::test]
async fn clubs_see_only_their_own_eligible_acts() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let (_admin, club, act) = setup(&app, AUTO_MAIL).await;
    let (other, other_id) = app.create_club_owner("Erika Beispiel", "RC Andere").await;
    assert_eq!(view(&app, &other, &act).await.status, StatusCode::FORBIDDEN);
    assert_eq!(
        save(&app, &other, &act, SHARE, None, b"").await.status,
        StatusCode::FORBIDDEN
    );
    save(&app, &club, &act, SHARE, None, PDF).await;
    let pdf = format!("/api/query/get_video_application_pdf?act_id={act}");
    assert_eq!(
        app.get(&pdf, Some(&other)).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(app.get(&pdf, None).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        app.get("/api/query/list_video_applications", Some(&other))
            .await
            .status,
        StatusCode::FORBIDDEN
    );

    // A group act is not eligible (only single is).
    let pair_act = app.create_group(&other, other_id, "Gruppe Eins").await;
    let response = save(&app, &other, &pair_act.to_string(), SHARE, None, b"").await;
    assert_eq!(
        response.status,
        StatusCode::FORBIDDEN,
        "{:?}",
        response.body
    );
    assert_eq!(
        view(&app, &other, &pair_act.to_string()).await.body["eligible"],
        false
    );
}

#[tokio::test]
async fn tracking_resets_on_url_or_pdf_but_not_on_a_password() {
    let app = TestApp::with_mailpit(common::in_memory_migrated().await).await;
    let (admin, club, act) = setup(&app, AUTO_MAIL).await;

    let response = save(&app, &club, &act, SHARE, None, PDF).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert_eq!(response.body["application"]["status"], "pending");
    assert_eq!(response.body["application"]["has_pdf"], true);
    let list = app
        .get("/api/query/list_video_applications", Some(&admin))
        .await;
    let first = list.body["applications"][0].clone();
    assert_eq!(first["has_pdf"], true);
    assert_eq!(first["clubs"], "RC Beispiel");

    decide(&app, &admin, &act, "confirmed", "Passt.").await;
    let body = view(&app, &club, &act).await.body;
    assert_eq!(body["application"]["status"], "confirmed");
    assert_eq!(body["application"]["public_note"], "Passt.");

    // A password alone keeps the decision; an unchanged save does nothing.
    let nothing = save(&app, &club, &act, SHARE, None, b"").await;
    assert_eq!(nothing.body["application"]["status"], "confirmed");
    let password = save(&app, &club, &act, SHARE, Some("geheim-pw"), b"").await;
    assert_eq!(password.body["application"]["status"], "confirmed");
    assert_eq!(password.body["application"]["has_password"], true);

    // A new URL resets the decision and drops the old password.
    let url = save(
        &app,
        &club,
        &act,
        "https://cloud.example.org/s/Neu",
        None,
        b"",
    )
    .await;
    assert_eq!(url.body["application"]["status"], "pending");
    assert_eq!(url.body["application"]["public_note"], "");
    assert_eq!(url.body["application"]["has_password"], false);
    decide(&app, &admin, &act, "denied", "").await;
    // So does a new PDF.
    let pdf = save(
        &app,
        &club,
        &act,
        "https://cloud.example.org/s/Neu",
        None,
        PDF,
    )
    .await;
    assert_eq!(pdf.body["application"]["status"], "pending");

    let kinds: Vec<_> = pdf.body["application"]["history"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["kind"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        kinds,
        [
            "submitted",
            "decided",
            "password_updated",
            "resubmitted",
            "decided",
            "resubmitted"
        ]
    );
    // One PDF file is left: replaced ones are removed.
    let files = std::fs::read_dir(app.data_path().join("video_applications"))
        .unwrap()
        .count();
    assert_eq!(files, 1);
    let download = app
        .get_raw(
            &format!("/api/query/get_video_application_pdf?act_id={act}"),
            &[(axum::http::header::COOKIE, &club)],
        )
        .await;
    assert!(download.bytes.starts_with(b"%PDF"));
}

#[tokio::test]
async fn the_deadline_closes_clubs_but_not_the_review() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let (admin, club, act) = setup(&app, AUTO_MAIL).await;
    save(&app, &club, &act, SHARE, None, b"").await;
    set_settings(
        &app,
        &admin,
        settings(AUTO_MAIL, json!("2020-01-01T00:00:00+01:00")),
    )
    .await;
    let response = save(&app, &club, &act, "https://example.org/new.mp4", None, b"").await;
    assert_eq!(response.status, StatusCode::FORBIDDEN);
    assert_eq!(view(&app, &club, &act).await.body["can_edit"], false);
    decide(&app, &admin, &act, "denied", "Zu spät.").await;
    assert_eq!(
        view(&app, &club, &act).await.body["application"]["status"],
        "denied"
    );
}

#[tokio::test]
async fn one_application_per_act() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let (_admin, club, act) = setup(&app, AUTO_MAIL).await;
    save(&app, &club, &act, SHARE, None, b"").await;
    let duplicate = sqlx::query(
        "INSERT INTO video_applications (id, act_id, video_url, submitted_at, updated_at)
        SELECT randomblob(16), act_id, video_url, submitted_at, updated_at FROM video_applications",
    )
    .execute(&app.db)
    .await;
    assert!(duplicate.is_err());
}

#[tokio::test]
async fn only_the_automatic_submission_mails_and_always_both_lists() {
    for (preset, mailed) in [
        (AUTO_MAIL, true),
        (AUTO_MAIL_UNTRACKED, true),
        (UPLOAD_CLUB_MAIL, false),
    ] {
        let app = TestApp::with_mailpit(common::in_memory_migrated().await).await;
        let (_admin, club, act) = setup(&app, preset).await;
        let response = save(&app, &club, &act, SHARE, Some("geheim-pw"), PDF).await;
        assert_eq!(response.status, StatusCode::OK, "{preset:?}");
        let mails = app.mails().await;
        if !mailed {
            // The club sends the mail itself: the app sends nothing, not even a receipt.
            assert!(mails.is_empty(), "{preset:?}: {mails:#?}");
            continue;
        }
        let to: Vec<_> = mails.iter().flat_map(|m| m.to.clone()).collect();
        // Every mail has one recipient: identical messages, sent separately.
        assert!(mails.iter().all(|m| m.to.len() == 1), "{preset:?}");
        assert!(to.contains(&"event@example.org".to_string()), "{preset:?}");
        assert!(to.contains(&"reps@example.org".to_string()), "{preset:?}");
        // The receipt goes to the submitter's verified address only.
        let receipt = mails
            .iter()
            .find(|m| m.to[0] == "max.mueller@cup.test")
            .unwrap();
        assert!(receipt.attachments.is_empty());
        assert!(!receipt.text.contains("geheim-pw"));
        for mail in mails.iter().filter(|m| m.to[0].ends_with("@example.org")) {
            assert!(!mail.attachments.is_empty(), "{preset:?}");
            assert!(mail.text.contains(SHARE) && mail.text.contains("geheim-pw"));
            assert!(mail.text.contains("RC Beispiel"));
        }
    }
}

#[tokio::test]
async fn club_tracking_decides_status_and_decision_mails() {
    for tracking in [true, false] {
        let app = TestApp::with_mailpit(common::in_memory_migrated().await).await;
        let (admin, club, act) = setup(&app, ("upload_auto_mail", tracking)).await;
        let saved = save(&app, &club, &act, SHARE, None, PDF).await;
        let mails_before = app.mails().await.len();
        // Admins record the decision either way.
        decide(&app, &admin, &act, "confirmed", "Alles gut.").await;
        let body = view(&app, &club, &act).await.body;
        assert_eq!(body["club_tracking"], tracking);
        let application = &body["application"];
        assert_eq!(application["status"] == "confirmed", tracking);
        assert_eq!(
            application["history"].as_array().unwrap().is_empty(),
            !tracking
        );
        assert_eq!(saved.body["application"]["status"] == "pending", tracking);
        let decision_mails = app.mails().await.len() - mails_before;
        assert_eq!(decision_mails, usize::from(tracking), "tracking {tracking}");
        let list = app
            .get("/api/query/list_video_applications", Some(&admin))
            .await;
        assert_eq!(list.body["applications"][0]["status"], "confirmed");
    }
}

#[tokio::test]
async fn the_upload_club_mail_submission_takes_a_pdf() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let (_admin, club, act) = setup(&app, UPLOAD_CLUB_MAIL).await;
    let response = save(&app, &club, &act, SHARE, None, PDF).await;
    assert_eq!(response.body["application"]["has_pdf"], true);
}

#[tokio::test]
async fn the_view_names_the_act_for_the_mail_the_club_sends() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let (_admin, club, act) = setup(&app, CLUB_MAIL).await;
    let body = view(&app, &club, &act).await.body;
    assert_eq!(body["submission"], "club_mail");
    assert_eq!(body["act"]["act_type"], "single");
    assert_eq!(body["act"]["clubs"], "RC Beispiel");
    assert_eq!(body["act"]["riders"], json!(["Anna Muster"]));
    assert!(body["act"]["name"].is_string());
}

#[tokio::test]
async fn a_later_password_update_is_marked_and_decisions_reach_the_submitter() {
    let app = TestApp::with_mailpit(common::in_memory_migrated().await).await;
    let (admin, club, act) = setup(&app, AUTO_MAIL).await;
    save(&app, &club, &act, SHARE, None, PDF).await;
    decide(&app, &admin, &act, "confirmed", "Alles gut.").await;
    save(&app, &club, &act, SHARE, Some("neu-pw"), b"").await;
    let mails = app.mails().await;
    // Application to both contacts and the receipt, the decision, then the
    // update to both contacts.
    assert_eq!(mails.len(), 6, "{mails:#?}");
    let status = &mails[3];
    assert_eq!(status.to, ["max.mueller@cup.test"]);
    assert!(status.text.contains("bestätigt") && status.text.contains("Alles gut."));
    assert!(status.attachments.is_empty());
    let update = &mails[4];
    assert_eq!(update.to, ["event@example.org"]);
    assert_eq!(mails[5].to, ["reps@example.org"]);
    assert!(update.subject.starts_with("Aktualisierung"));
    assert!(update.text.contains("AKTUALISIERUNG"));
    assert!(update.text.contains("Ursprünglich eingereicht am"));
    assert!(update.text.contains("bestätigt"));
    assert!(update.text.contains("neu-pw"));
    assert!(update.attachments.is_empty());
}

#[tokio::test]
async fn a_failing_mail_does_not_fail_the_save() {
    // No mail server: every send fails.
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let (admin, club, act) = setup(&app, AUTO_MAIL).await;
    let response = save(&app, &club, &act, SHARE, None, PDF).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    decide(&app, &admin, &act, "denied", "").await;
}

/// Settings without own contacts, representatives or deadline, with `preset`.
fn bare_settings(preset: Preset, groups: Value) -> Value {
    let mut bare = settings(preset, Value::Null);
    bare["event_contacts"] = json!([]);
    bare["federation_representatives"] = json!([]);
    bare["federation_representative_groups"] = groups;
    bare
}

#[tokio::test]
async fn the_default_event_contact_gets_the_mail_while_no_contact_is_set() {
    let app = TestApp::with_mailpit(common::in_memory_migrated().await).await;
    let (admin, club, act) = setup(&app, AUTO_MAIL).await;
    sqlx::query("UPDATE competition SET name = 'Cup 2027', contact_email = 'orga@example.org'")
        .execute(&app.db)
        .await
        .unwrap();
    set_settings(&app, &admin, bare_settings(AUTO_MAIL, json!([]))).await;

    let response = save(&app, &club, &act, SHARE, None, b"").await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert_eq!(
        response.body["event_contacts"],
        json!([{ "name": "Veranstalter: Cup 2027", "email": "orga@example.org" }])
    );
    let mails = app.mails().await;
    assert!(mails.iter().any(|m| m.to == ["orga@example.org"]));
    assert!(mails.iter().all(|m| m.to != ["event@example.org"]));
}

#[tokio::test]
async fn group_members_are_representatives_and_get_the_mail() {
    let app = TestApp::with_mailpit(common::in_memory_migrated().await).await;
    let (admin, club, act) = setup(&app, AUTO_MAIL).await;
    let person = app
        .post(
            "/api/command/save_federation_representative",
            json!({ "id": null, "name": "Lena Beispiel", "email": "lena@example.org", "label": "Nord" }),
            Some(&admin),
        )
        .await;
    assert_eq!(person.status, StatusCode::OK, "{:?}", person.body);
    let group = app
        .post(
            "/api/command/save_federation_representative_group",
            json!({ "id": null, "name": "Nord", "members": [person.body["id"]] }),
            Some(&admin),
        )
        .await;
    assert_eq!(group.status, StatusCode::OK, "{:?}", group.body);
    // The event's own representative and a group member with the same address once.
    let mut with_group = bare_settings(AUTO_MAIL, json!([group.body["id"]]));
    with_group["federation_representatives"] = json!([
        { "name": "Erika Beispiel", "email": "LENA@example.org", "label": "" }
    ]);
    set_settings(&app, &admin, with_group).await;

    let response = save(&app, &club, &act, SHARE, None, b"").await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert_eq!(
        response.body["federation_representatives"],
        json!([{ "name": "Erika Beispiel", "email": "LENA@example.org", "label": "" }])
    );
    let to: Vec<_> = app
        .mails()
        .await
        .iter()
        .flat_map(|m| m.to.clone())
        .collect();
    let count = to
        .iter()
        .filter(|a| a.eq_ignore_ascii_case("lena@example.org"))
        .count();
    assert_eq!(count, 1, "{to:?}");
}

#[tokio::test]
async fn an_empty_deadline_closes_at_the_default_deadline() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let (_admin, club, act) = setup(&app, AUTO_MAIL).await;
    sqlx::query("DELETE FROM timeplan")
        .execute(&app.db)
        .await
        .unwrap();

    sqlx::query("UPDATE competition SET start_date = '2099-06-05'")
        .execute(&app.db)
        .await
        .unwrap();
    let open = view(&app, &club, &act).await.body;
    assert_eq!(open["can_edit"], true);
    assert_eq!(open["deadline"], "2099-06-04T10:00:00Z");

    sqlx::query("UPDATE competition SET start_date = '2020-01-01'")
        .execute(&app.db)
        .await
        .unwrap();
    let closed = view(&app, &club, &act).await.body;
    assert_eq!(closed["can_edit"], false);
    assert_eq!(closed["deadline"], "2019-12-31T11:00:00Z");
    assert_eq!(
        save(&app, &club, &act, SHARE, None, b"").await.status,
        StatusCode::FORBIDDEN
    );
}
