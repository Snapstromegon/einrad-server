//! While the rack in the hall is in charge, this server refuses changes
//! (ADR 0044): every command and the player's websocket, in this one place.

use std::sync::Arc;

use axum::{
    Extension,
    extract::Request,
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::{
    http_server::{HttpError, HttpServerOptions},
    rack,
    reloadable_sqlite::ReloadableSqlite,
};

/// The commands that stay: logging in and out, the push itself, the switch,
/// `reload_db` (it loads the database `make sync-up` copied back, which ends
/// the rack's time) and the poll of already paired displays.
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

pub async fn refuse_while_in_charge(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path();
    let changes = path == "/api/ws/player"
        || path
            .strip_prefix("/api/command/")
            .is_some_and(|command| !ALLOWED.contains(&command));
    if changes {
        let pool = db.get().await.clone();
        match rack::in_charge(&pool, &options.rack).await {
            Ok(false) => {}
            Ok(true) => {
                return HttpError::Conflict(
                    "Der Wettkampf läuft gerade auf dem Server in der Halle. \
                     Änderungen sind hier gesperrt."
                        .into(),
                )
                .into_response();
            }
            Err(e) => return HttpError::from(e).into_response(),
        }
    }
    next.run(request).await
}
