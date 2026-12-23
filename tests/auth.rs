//! Integration tests for registration, login and account recovery.

mod common;

use axum::http::StatusCode;
use common::{BASE_URL, PASSWORD, TestApp, closed_registration, email_for, mailpit::FROM_ADDRESS};
use einrad_server::{ids::UserId, system_settings::SmtpSettings};
use serde_json::json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

fn register_body(name: &str, password: &str) -> serde_json::Value {
    json!({ "name": name, "email": email_for(name), "password": password })
}

#[tokio::test]
async fn register_creates_unverified_user_logs_in_and_sends_mail() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::with_mailpit(db).await;

    let response = app
        .post(
            "/api/command/register",
            register_body("Alex", PASSWORD),
            None,
        )
        .await;

    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let cookie = response.jwt_cookie().expect("register sets jwt cookie");
    let user_id = response.body["user_id"].as_str().unwrap();

    let whoami = app.get("/api/query/whoami", Some(&cookie)).await;
    assert_eq!(whoami.status, StatusCode::OK);
    assert_eq!(whoami.body["id"], user_id);
    assert_eq!(whoami.body["email"], email_for("Alex"));
    assert_eq!(whoami.body["email_verification"], "pending");
    assert_eq!(whoami.body["roles"], serde_json::json!([]));

    let mail = app.single_mail().await;
    assert_eq!(mail.from, FROM_ADDRESS);
    assert_eq!(mail.to, vec![email_for("Alex")]);
    assert_eq!(mail.subject, "Einradevent 2027 (Demo) - Email bestätigen");
    assert!(mail.text.starts_with("Hallo Alex,"), "{}", mail.text);
    assert!(
        mail.text.contains("Dein Einradevent 2027 (Demo) Team")
            && !mail.text.contains("Freestyle Cup"),
        "{}",
        mail.text
    );
    assert!(
        mail.link()
            .starts_with(&format!("{BASE_URL}/verify_email?token=")),
        "{}",
        mail.link()
    );
}

#[tokio::test]
async fn register_without_smtp_skips_the_verification_and_sends_no_mail() {
    let app = TestApp::without_smtp(common::in_memory_migrated().await).await;

    let response = app
        .post(
            "/api/command/register",
            register_body("Alex", PASSWORD),
            None,
        )
        .await;

    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let cookie = response.jwt_cookie().expect("register sets jwt cookie");
    let whoami = app.get("/api/query/whoami", Some(&cookie)).await;
    assert_eq!(whoami.body["email_verification"], "skipped");
    let tokens: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM mail_verification")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(tokens, 0);
}

#[tokio::test]
async fn the_mail_endpoints_are_unavailable_without_smtp() {
    let app = TestApp::without_smtp(common::in_memory_migrated().await).await;
    let cookie = app.cookie_for(app.create_user("Max Müller", false).await);
    for (path, body) in [
        (
            "/api/command/request_password_reset",
            json!({ "email": email_for("Max Müller") }),
        ),
        ("/api/command/resend_mail_validation", json!({})),
    ] {
        let response = app.post(path, body, Some(&cookie)).await;
        assert_eq!(response.status, StatusCode::SERVICE_UNAVAILABLE, "{path}");
        assert_eq!(
            response.body["message"],
            "Der Mailversand ist nicht eingerichtet."
        );
    }
    for table in ["password_resets", "mail_verification"] {
        let rows: i64 =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}")))
                .fetch_one(&app.db)
                .await
                .unwrap();
        assert_eq!(rows, 0, "{table}");
    }
}

#[tokio::test]
async fn register_keeps_the_account_when_the_mail_fails() {
    let db = common::in_memory_migrated().await;
    // No mail server is reachable for this app.
    let app = TestApp::new(db).await;

    let response = app
        .post(
            "/api/command/register",
            register_body("Alex", PASSWORD),
            None,
        )
        .await;

    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let cookie = response.jwt_cookie().expect("register sets jwt cookie");
    let whoami = app.get("/api/query/whoami", Some(&cookie)).await;
    assert_eq!(whoami.body["email_verification"], "pending");
}

#[tokio::test]
async fn register_stores_hashed_password() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::with_mailpit(db).await;
    app.post(
        "/api/command/register",
        register_body("Alex", PASSWORD),
        None,
    )
    .await;

    let stored: String = sqlx::query_scalar("SELECT password FROM users WHERE name = 'Alex'")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_ne!(stored, PASSWORD);
    assert!(password_auth::verify_password(PASSWORD, &stored).is_ok());
}

#[tokio::test]
async fn register_rejects_weak_password() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::with_mailpit(db).await;

    let response = app
        .post(
            "/api/command/register",
            register_body("Alex", "password"),
            None,
        )
        .await;

    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(response.body["type"], "Generic");
    assert!(
        response.body["message"]
            .as_str()
            .unwrap()
            .contains("Kategorien")
    );
    assert!(app.mails().await.is_empty());
}

#[tokio::test]
async fn register_rejects_duplicate_email() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::with_mailpit(db).await;
    app.post(
        "/api/command/register",
        register_body("Alex", PASSWORD),
        None,
    )
    .await;

    let mut body = register_body("Other Name", PASSWORD);
    body["email"] = json!(email_for("Alex"));
    let response = app.post("/api/command/register", body, None).await;

    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(
        response.body["message"]
            .as_str()
            .unwrap()
            .contains("bereits registriert")
    );
    assert_eq!(app.mails().await.len(), 1);
}

#[tokio::test]
async fn register_is_forbidden_outside_registration_period() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::with_status(db, closed_registration()).await;

    let response = app
        .post(
            "/api/command/register",
            register_body("Alex", PASSWORD),
            None,
        )
        .await;

    assert_eq!(response.status, StatusCode::FORBIDDEN);
    assert_eq!(
        response.body,
        json!({ "type": "StatusCode", "message": 403 })
    );
}

#[tokio::test]
async fn verify_email_marks_user_verified_and_consumes_token() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::with_mailpit(db).await;
    app.post(
        "/api/command/register",
        register_body("Alex", PASSWORD),
        None,
    )
    .await;
    let token = app.single_mail().await.token();

    let response = app
        .post("/api/command/verify_email", json!({ "token": token }), None)
        .await;

    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let cookie = response.jwt_cookie().expect("verify_email sets jwt cookie");
    let whoami = app.get("/api/query/whoami", Some(&cookie)).await;
    assert_eq!(whoami.body["email_verification"], "verified");
    assert_eq!(whoami.body["email_verification"], "verified");

    let reused = app
        .post("/api/command/verify_email", json!({ "token": token }), None)
        .await;
    assert_eq!(reused.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn resend_mail_validation_replaces_the_previous_token() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::with_mailpit(db).await;
    let register = app
        .post(
            "/api/command/register",
            register_body("Alex", PASSWORD),
            None,
        )
        .await;
    let cookie = register.jwt_cookie().unwrap();

    let response = app
        .post(
            "/api/command/resend_mail_validation",
            json!({}),
            Some(&cookie),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);

    let mails = app.mails().await;
    assert_eq!(mails.len(), 2);
    assert_eq!(mails[1].to, vec![email_for("Alex")]);
    assert_eq!(
        mails[1].subject,
        "Einradevent 2027 (Demo) - Email bestätigen"
    );
    let (old_token, new_token) = (mails[0].token(), mails[1].token());
    assert_ne!(old_token, new_token);

    let old = app
        .post(
            "/api/command/verify_email",
            json!({ "token": old_token }),
            None,
        )
        .await;
    assert_eq!(old.status, StatusCode::NOT_FOUND);
    let new = app
        .post(
            "/api/command/verify_email",
            json!({ "token": new_token }),
            None,
        )
        .await;
    assert_eq!(new.status, StatusCode::OK);
}

#[tokio::test]
async fn resend_mail_validation_requires_login() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::with_mailpit(db).await;
    let response = app
        .post("/api/command/resend_mail_validation", json!({}), None)
        .await;
    assert_eq!(response.status, StatusCode::UNAUTHORIZED);
    assert!(app.mails().await.is_empty());
}

#[tokio::test]
async fn verify_email_with_unknown_token_is_not_found() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let response = app
        .post(
            "/api/command/verify_email",
            json!({ "token": Uuid::new_v4() }),
            None,
        )
        .await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn login_with_correct_password_sets_cookie() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let user_id = app.create_user("Alex", false).await;

    let response = app
        .post(
            "/api/command/login",
            json!({ "email": email_for("Alex"), "password": PASSWORD }),
            None,
        )
        .await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.body["user_id"], user_id.to_string());
    let cookie = response.jwt_cookie().unwrap();
    let whoami = app.get("/api/query/whoami", Some(&cookie)).await;
    assert_eq!(whoami.body["id"], user_id.to_string());
}

#[tokio::test]
async fn login_with_wrong_password_or_unknown_email_is_unauthorized() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    app.create_user("Alex", false).await;

    for body in [
        json!({ "email": email_for("Alex"), "password": "Falsch-Passwort1" }),
        json!({ "email": "nobody@cup.test", "password": PASSWORD }),
    ] {
        let response = app.post("/api/command/login", body, None).await;
        assert_eq!(response.status, StatusCode::UNAUTHORIZED);
        assert_eq!(response.body, json!({ "type": "InvalidCredentials" }));
        assert!(response.jwt_cookie().is_none());
    }
}

#[tokio::test]
async fn logout_clears_jwt_cookie() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;

    let response = app.post("/api/command/logout", json!(null), None).await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.jwt_cookie().as_deref(), Some("jwt="));
}

#[tokio::test]
async fn whoami_requires_valid_jwt() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;

    let missing = app.get("/api/query/whoami", None).await;
    assert_eq!(missing.status, StatusCode::UNAUTHORIZED);

    let invalid = app.get("/api/query/whoami", Some("jwt=not-a-token")).await;
    assert_eq!(invalid.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn jwt_for_deleted_user_is_rejected() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let cookie = app.cookie_for(UserId::new());

    let response = app.get("/api/query/whoami", Some(&cookie)).await;

    assert_eq!(response.status, StatusCode::UNAUTHORIZED);
    assert_eq!(response.body, "User not found");
}

#[tokio::test]
async fn password_reset_flow_replaces_password() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::with_mailpit(db).await;
    app.create_user("Alex", false).await;

    let request = app
        .post(
            "/api/command/request_password_reset",
            json!({ "email": email_for("Alex") }),
            None,
        )
        .await;
    assert_eq!(request.status, StatusCode::OK, "{:?}", request.body);
    let mail = app.single_mail().await;
    assert_eq!(mail.to, vec![email_for("Alex")]);
    assert_eq!(
        mail.subject,
        "Einradevent 2027 (Demo) - Passwort zurücksetzen"
    );
    assert!(mail.text.starts_with("Hallo Alex,"), "{}", mail.text);
    assert!(
        mail.text.contains("Dein Einradevent 2027 (Demo) Team")
            && !mail.text.contains("Freestyle Cup"),
        "{}",
        mail.text
    );
    assert!(
        mail.link()
            .starts_with(&format!("{BASE_URL}/reset_password?token=")),
        "{}",
        mail.link()
    );

    let token = mail.token();
    let new_password = "Neues-Passwort2";
    let reset = app
        .post(
            "/api/command/reset_password",
            json!({ "token": token, "new_password": new_password }),
            None,
        )
        .await;
    assert_eq!(reset.status, StatusCode::OK, "{:?}", reset.body);

    let old_login = app
        .post(
            "/api/command/login",
            json!({ "email": email_for("Alex"), "password": PASSWORD }),
            None,
        )
        .await;
    assert_eq!(old_login.status, StatusCode::UNAUTHORIZED);

    let new_login = app
        .post(
            "/api/command/login",
            json!({ "email": email_for("Alex"), "password": new_password }),
            None,
        )
        .await;
    assert_eq!(new_login.status, StatusCode::OK);

    let reused = app
        .post(
            "/api/command/reset_password",
            json!({ "token": token, "new_password": "Noch-Eins3" }),
            None,
        )
        .await;
    assert_eq!(reused.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn requesting_a_new_reset_invalidates_the_previous_token() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::with_mailpit(db).await;
    app.create_user("Alex", false).await;
    let body = json!({ "email": email_for("Alex") });

    app.post("/api/command/request_password_reset", body.clone(), None)
        .await;
    // The first mail has to be in before the second, to know which is which.
    app.mails_after(1).await;
    app.post("/api/command/request_password_reset", body, None)
        .await;
    let mails = app.mails_after(2).await;
    assert_eq!(mails.len(), 2);
    let (first, second) = (mails[0].token(), mails[1].token());

    assert_ne!(first, second);
    let response = app
        .post(
            "/api/command/reset_password",
            json!({ "token": first, "new_password": "Neues-Passwort2" }),
            None,
        )
        .await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn reset_password_rejects_weak_password_and_keeps_token() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::with_mailpit(db).await;
    app.create_user("Alex", false).await;
    app.post(
        "/api/command/request_password_reset",
        json!({ "email": email_for("Alex") }),
        None,
    )
    .await;
    let token = app.single_mail().await.token();

    let response = app
        .post(
            "/api/command/reset_password",
            json!({ "token": token, "new_password": "kurz" }),
            None,
        )
        .await;

    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);

    let retry = app
        .post(
            "/api/command/reset_password",
            json!({ "token": token, "new_password": "Neues-Passwort2" }),
            None,
        )
        .await;
    assert_eq!(retry.status, StatusCode::OK, "{:?}", retry.body);
}

#[tokio::test]
async fn password_reset_for_unknown_email_succeeds_without_a_mail() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::with_mailpit(db).await;

    let response = app
        .post(
            "/api/command/request_password_reset",
            json!({ "email": "nobody@cup.test" }),
            None,
        )
        .await;

    assert_eq!(response.status, StatusCode::OK);
    assert!(app.mails().await.is_empty());
}

/// Stores a token of `age` for the user in `table`.
async fn insert_token(app: &TestApp, table: &str, user: UserId, age: Duration) -> Uuid {
    let token = Uuid::new_v4();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO {table} (id, user_id, created_at) VALUES (?, ?, ?)"
    )))
    .bind(token)
    .bind(user)
    .bind(OffsetDateTime::now_utc() - age)
    .execute(&app.db)
    .await
    .unwrap();
    token
}

async fn count(app: &TestApp, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(&app.db).await.unwrap()
}

/// Makes `event` (e.g. `DELETE ON users`) fail, to check what rolls back.
async fn break_statement(app: &TestApp, event: &str) {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "CREATE TRIGGER broken BEFORE {event} BEGIN SELECT RAISE(ABORT, 'broken'); END"
    )))
    .execute(&app.db)
    .await
    .unwrap();
}

async fn can_log_in(app: &TestApp, password: &str) -> bool {
    let body = json!({ "email": email_for("Max Müller"), "password": password });
    app.post("/api/command/login", body, None).await.status == StatusCode::OK
}

async fn reset(app: &TestApp, token: Uuid) -> common::TestResponse {
    let body = json!({ "token": token, "new_password": "Neues-Passwort2" });
    app.post("/api/command/reset_password", body, None).await
}

async fn verify(app: &TestApp, token: Uuid) -> common::TestResponse {
    let body = json!({ "token": token });
    app.post("/api/command/verify_email", body, None).await
}

#[tokio::test]
async fn reset_links_expire_after_an_hour() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let user = app.create_user("Max Müller", false).await;

    let token = insert_token(&app, "password_resets", user, Duration::minutes(61)).await;
    let expired = reset(&app, token).await;
    let unknown = reset(&app, Uuid::new_v4()).await;
    assert_eq!(expired.status, StatusCode::NOT_FOUND);
    assert_eq!(expired.body, unknown.body);
    assert!(
        expired.body["message"]
            .as_str()
            .unwrap()
            .contains("abgelaufen"),
        "{}",
        expired.body
    );
    assert!(can_log_in(&app, PASSWORD).await);

    let token = insert_token(&app, "password_resets", user, Duration::minutes(59)).await;
    assert_eq!(reset(&app, token).await.status, StatusCode::OK);
    assert!(can_log_in(&app, "Neues-Passwort2").await);
}

#[tokio::test]
async fn verification_links_expire_after_seven_days() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let user = app.create_user("Max Müller", false).await;
    sqlx::query("UPDATE users SET email_verification = 'pending'")
        .execute(&app.db)
        .await
        .unwrap();
    let day = Duration::days(1);
    let hour = Duration::hours(1);

    let token = insert_token(&app, "mail_verification", user, day * 7 + hour).await;
    let expired = verify(&app, token).await;
    assert_eq!(expired.status, StatusCode::NOT_FOUND);
    assert!(expired.jwt_cookie().is_none());
    assert_eq!(expired.body, verify(&app, Uuid::new_v4()).await.body);
    let pending = "SELECT COUNT(*) FROM users WHERE email_verification = 'pending'";
    assert_eq!(count(&app, pending).await, 1);

    let token = insert_token(&app, "mail_verification", user, day * 7 - hour).await;
    assert_eq!(verify(&app, token).await.status, StatusCode::OK);
    assert_eq!(count(&app, pending).await, 0);
}

#[tokio::test]
async fn requesting_a_reset_does_not_reveal_whether_the_account_exists() {
    // A mail server that takes the connection but never says anything.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let smtp = SmtpSettings {
        server: format!("smtp://{}", silent.local_addr().unwrap()),
        user: FROM_ADDRESS.into(),
        password: "test".into(),
    };
    let app = TestApp::with_configured_smtp(common::in_memory_migrated().await, smtp).await;
    app.create_user("Max Müller", false).await;

    let mut replies = Vec::new();
    for email in [email_for("Max Müller"), email_for("Nobody")] {
        let request = app.post(
            "/api/command/request_password_reset",
            json!({ "email": email }),
            None,
        );
        let reply = tokio::time::timeout(std::time::Duration::from_secs(5), request)
            .await
            .expect("the answer doesn't wait for the mail server");
        replies.push((reply.status, reply.body));
    }

    assert_eq!(replies[0].0, StatusCode::OK);
    assert_eq!(replies[0], replies[1]);
    assert_eq!(count(&app, "SELECT COUNT(*) FROM password_resets").await, 1);
}

#[tokio::test]
async fn a_failed_mail_resend_hides_the_server_error() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let cookie = app.cookie_for(app.create_user("Max Müller", false).await);

    let response = app
        .post(
            "/api/command/resend_mail_validation",
            json!({}),
            Some(&cookie),
        )
        .await;

    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        response.body["message"],
        "Die E-Mail konnte nicht gesendet werden. Bitte später erneut versuchen."
    );
}

#[tokio::test]
async fn a_failed_reset_keeps_the_old_password() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let user = app.create_user("Max Müller", false).await;
    let token = insert_token(&app, "password_resets", user, Duration::ZERO).await;
    break_statement(&app, "DELETE ON password_resets").await;

    assert_eq!(
        reset(&app, token).await.status,
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert!(can_log_in(&app, PASSWORD).await);
}

#[tokio::test]
async fn a_failed_verification_leaves_the_address_unverified() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let user = app.create_user("Max Müller", false).await;
    sqlx::query("UPDATE users SET email_verification = 'pending'")
        .execute(&app.db)
        .await
        .unwrap();
    let token = insert_token(&app, "mail_verification", user, Duration::ZERO).await;
    break_statement(&app, "DELETE ON mail_verification").await;

    assert_eq!(
        verify(&app, token).await.status,
        StatusCode::INTERNAL_SERVER_ERROR
    );
    let pending = "SELECT COUNT(*) FROM users WHERE email_verification = 'pending'";
    assert_eq!(count(&app, pending).await, 1);
}

#[tokio::test]
async fn a_failed_token_insert_rolls_the_whole_command_back() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let user = app.create_user("Max Müller", false).await;
    let cookie = app.cookie_for(user);
    insert_token(&app, "mail_verification", user, Duration::ZERO).await;
    insert_token(&app, "password_resets", user, Duration::ZERO).await;

    break_statement(&app, "INSERT ON mail_verification").await;
    for (path, body) in [
        ("/api/command/register", register_body("Alex", PASSWORD)),
        ("/api/command/resend_mail_validation", json!({})),
    ] {
        let response = app.post(path, body, Some(&cookie)).await;
        assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR, "{path}");
    }
    assert_eq!(count(&app, "SELECT COUNT(*) FROM users").await, 1);
    assert_eq!(
        count(&app, "SELECT COUNT(*) FROM mail_verification").await,
        1
    );

    sqlx::query("DROP TRIGGER broken")
        .execute(&app.db)
        .await
        .unwrap();
    break_statement(&app, "INSERT ON password_resets").await;
    let response = app
        .post(
            "/api/command/request_password_reset",
            json!({ "email": email_for("Max Müller") }),
            None,
        )
        .await;
    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(count(&app, "SELECT COUNT(*) FROM password_resets").await, 1);
}
