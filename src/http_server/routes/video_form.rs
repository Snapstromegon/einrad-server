//! The application forms of the video qualification as PDFs (#415): the one
//! built into the server at `/api/video-form/bundled` and an uploaded one at
//! `/api/video-form/uploaded`. Public: they're blank forms for the clubs.

use std::sync::Arc;

use axum::{
    Extension,
    http::{
        HeaderValue, StatusCode,
        header::{CACHE_CONTROL, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS},
    },
    response::{IntoResponse, Response},
};
use tracing::warn;

use crate::{
    http_server::{HttpServerOptions, routes::command::set_video_form_pdf::FORMS_DIR},
    reloadable_sqlite::ReloadableSqlite,
};

/// "Antrag auf eine Videoqualifikation im Einrad Freestyle", Stand 09.06.2026.
pub const BUNDLED_FORM: &[u8] = include_bytes!(
    "../../../docs/sources/Antrag-auf-eine-Videoqualifikation-im-Einrad-Freestyle_2026.pdf"
);

fn pdf(bytes: Vec<u8>, cache: &'static str) -> Response {
    (
        [
            (CONTENT_TYPE, HeaderValue::from_static("application/pdf")),
            (CACHE_CONTROL, HeaderValue::from_static(cache)),
            (X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")),
        ],
        bytes,
    )
        .into_response()
}

/// The form built into the server.
pub async fn bundled() -> Response {
    pdf(BUNDLED_FORM.to_vec(), "public, max-age=86400")
}

/// The uploaded form; 404 without one.
pub async fn uploaded(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(http_options): Extension<Arc<HttpServerOptions>>,
) -> Response {
    let db = db.get().await.clone();
    let name =
        match sqlx::query_scalar!("SELECT form_pdf FROM video_qualification_settings WHERE id = 1")
            .fetch_one(&db)
            .await
        {
            Ok(Some(name)) => name,
            Ok(None) => return StatusCode::NOT_FOUND.into_response(),
            Err(e) => {
                warn!("Cannot read the uploaded form's name: {e}");
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            }
        };
    // A new upload gets a new name, so the URL's content can change at any time.
    match tokio::fs::read(http_options.data_path.join(FORMS_DIR).join(&name)).await {
        Ok(bytes) => pdf(bytes, "no-cache"),
        Err(e) => {
            warn!("Cannot read the uploaded form {name}: {e}");
            StatusCode::NOT_FOUND.into_response()
        }
    }
}
