//! Integration tests for the video qualification applications of the clubs
//! and their review (#416): modes, eligibility, the deadline, write-only share
//! passwords, history and mails.

mod common;

use axum::http::StatusCode;
use common::{TestApp, TestResponse};
use serde_json::{Value, json};

const PDF: &[u8] = b"%PDF-1.7 application";
const SHARE: &str = "https://cloud.example.org/s/AbCdEf";

fn settings(mode: &str, deadline: Value) -> Value {
    json!({
        "mode": mode,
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

async fn set_mode(app: &TestApp, admin: &str, mode: &str) {
    set_settings(app, admin, settings(mode, Value::Null)).await;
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

/// An admin, a club owner and the club's single act, in `mode`.
async fn setup(app: &TestApp, mode: &str) -> (String, String, String) {
    let admin = app.create_admin().await;
    set_mode(app, &admin, mode).await;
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

async fn decide(app: &TestApp, admin: &str, act: &str, status: &str, note: &str) {
    let response = app
        .post(
            "/api/command/decide_video_application",
            json!({ "act_id": act, "status": status, "public_note": note }),
            Some(admin),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
}

#[tokio::test]
async fn off_takes_no_new_club_actions_but_admins_still_review() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let (admin, club, act) = setup(&app, "link_tracking").await;
    assert_eq!(
        save(&app, &club, &act, SHARE, None, b"").await.status,
        StatusCode::OK
    );
    set_mode(&app, &admin, "off").await;

    let response = save(&app, &club, &act, "https://example.org/v2.mp4", None, b"").await;
    assert_eq!(response.status, StatusCode::FORBIDDEN);
    let body = view(&app, &club, &act).await.body;
    assert_eq!(body["mode"], "off");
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
async fn link_to_form_stores_the_link_and_shows_the_form_only() {
    let app = TestApp::with_mailpit(common::in_memory_migrated().await).await;
    let (admin, club, act) = setup(&app, "link_to_form").await;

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
    let (admin, club, act) = setup(&app, "link_to_form").await;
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
    let (_admin, club, act) = setup(&app, "link_tracking").await;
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
    let (admin, club, act) = setup(&app, "link_tracking").await;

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
    let (admin, club, act) = setup(&app, "link_tracking").await;
    save(&app, &club, &act, SHARE, None, b"").await;
    set_settings(
        &app,
        &admin,
        settings("link_tracking", json!("2020-01-01T00:00:00+01:00")),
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
    let (_admin, club, act) = setup(&app, "link_tracking").await;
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
async fn the_modes_decide_who_gets_the_application_mail() {
    for (mode, reps, pdf) in [
        ("on", true, true),
        ("on_without_rep_mail", false, true),
        ("link_tracking", false, true),
    ] {
        let app = TestApp::with_mailpit(common::in_memory_migrated().await).await;
        let (_admin, club, act) = setup(&app, mode).await;
        let response = save(&app, &club, &act, SHARE, Some("geheim-pw"), PDF).await;
        assert_eq!(response.status, StatusCode::OK, "{mode}");
        let mails = app.mails().await;
        let to: Vec<_> = mails.iter().flat_map(|m| m.to.clone()).collect();
        // Every mail has one recipient: identical messages, sent separately.
        assert!(mails.iter().all(|m| m.to.len() == 1), "{mode}");
        assert!(to.contains(&"event@example.org".to_string()), "{mode}");
        assert_eq!(to.contains(&"reps@example.org".to_string()), reps, "{mode}");
        // The receipt goes to the submitter's verified address only.
        let receipt = mails
            .iter()
            .find(|m| m.to[0] == "max.mueller@cup.test")
            .unwrap();
        assert!(receipt.attachments.is_empty());
        assert!(!receipt.text.contains("geheim-pw"));
        for mail in mails.iter().filter(|m| m.to[0].ends_with("@example.org")) {
            assert_eq!(!mail.attachments.is_empty(), pdf, "{mode}");
            assert!(mail.text.contains(SHARE) && mail.text.contains("geheim-pw"));
            assert!(mail.text.contains("RC Beispiel"));
        }
    }
}

#[tokio::test]
async fn a_later_password_update_is_marked_and_decisions_reach_the_submitter() {
    let app = TestApp::with_mailpit(common::in_memory_migrated().await).await;
    let (admin, club, act) = setup(&app, "on_without_rep_mail").await;
    save(&app, &club, &act, SHARE, None, PDF).await;
    decide(&app, &admin, &act, "confirmed", "Alles gut.").await;
    save(&app, &club, &act, SHARE, Some("neu-pw"), b"").await;
    let mails = app.mails().await;
    // Application + receipt, the decision, then the update.
    assert_eq!(mails.len(), 4, "{mails:#?}");
    let status = &mails[2];
    assert_eq!(status.to, ["max.mueller@cup.test"]);
    assert!(status.text.contains("bestätigt") && status.text.contains("Alles gut."));
    assert!(status.attachments.is_empty());
    let update = &mails[3];
    assert_eq!(update.to, ["event@example.org"]);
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
    let (admin, club, act) = setup(&app, "on").await;
    let response = save(&app, &club, &act, SHARE, None, PDF).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    decide(&app, &admin, &act, "denied", "").await;
}

/// Settings without own contacts, representatives or deadline, in `mode`.
fn bare_settings(mode: &str, groups: Value) -> Value {
    let mut bare = settings(mode, Value::Null);
    bare["event_contacts"] = json!([]);
    bare["federation_representatives"] = json!([]);
    bare["federation_representative_groups"] = groups;
    bare
}

#[tokio::test]
async fn the_default_event_contact_gets_the_mail_while_no_contact_is_set() {
    let app = TestApp::with_mailpit(common::in_memory_migrated().await).await;
    let (admin, club, act) = setup(&app, "link_tracking").await;
    sqlx::query("UPDATE competition SET name = 'Cup 2027', contact_email = 'orga@example.org'")
        .execute(&app.db)
        .await
        .unwrap();
    set_settings(&app, &admin, bare_settings("link_tracking", json!([]))).await;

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
async fn group_members_are_representatives_and_get_the_mail_only_in_on() {
    for (mode, mailed) in [("on", true), ("on_without_rep_mail", false)] {
        let app = TestApp::with_mailpit(common::in_memory_migrated().await).await;
        let (admin, club, act) = setup(&app, mode).await;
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
        let mut with_group = bare_settings(mode, json!([group.body["id"]]));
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
        assert_eq!(count, usize::from(mailed), "{mode}: {to:?}");
    }
}

#[tokio::test]
async fn an_empty_deadline_closes_at_the_default_deadline() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let (_admin, club, act) = setup(&app, "link_tracking").await;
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
