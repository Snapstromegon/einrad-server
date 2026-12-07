//! A competition file can't hand out roles (#523): `[[users]]` isn't part of
//! it, so a replace can't smuggle in a system admin.

mod common;

use axum::http::StatusCode;
use common::TestApp;
use serde_json::json;

const COMPETITION: &str = include_str!("fixtures/competition.toml");

#[tokio::test]
async fn a_competition_replace_cannot_smuggle_in_a_system_admin() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let organizer = app.create_organizer().await;
    let before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&app.db)
        .await
        .unwrap();

    for role in ["system_admin", "admin", "organizer"] {
        let file = format!(
            "{COMPETITION}\n[[users]]\nname = \"Max Müller\"\nemail = \"max@example.org\"\n\
             password = \"x\"\nroles = [\"{role}\"]\n"
        );
        let response = app
            .post(
                "/api/command/import_competition",
                json!({ "file": file }),
                Some(&organizer),
            )
            .await;
        assert_ne!(
            response.status,
            StatusCode::OK,
            "{role}: {:?}",
            response.body
        );
        assert!(
            response.body.to_string().contains("unknown field `users`"),
            "{role}: {:?}",
            response.body
        );
    }

    let after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(after, before);
    let system_admins: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM user_roles WHERE role = 'system_admin'")
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(system_admins, 0);
}
