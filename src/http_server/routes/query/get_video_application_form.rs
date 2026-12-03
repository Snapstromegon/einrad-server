use std::sync::Arc;

use axum::{
    Extension,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use tracing::instrument;

use crate::{
    http_server::{
        ClientError, HttpError, HttpServerOptions,
        extractor::auth::Auth,
        routes::{command::set_video_form_pdf::FORMS_DIR, query::get_song::SongBytes},
    },
    reloadable_sqlite::ReloadableSqlite,
    video_applications::{is_pdf_name, load_settings},
    video_qualification::{BUNDLED_FORM, FormSource, Mode},
};

/// The application form the event selected, when it is a file of this
/// server (the bundled or an uploaded PDF). A source that is a URL is
/// linked by `get_video_application` instead. Not available when the
/// qualification is off. Logged-in users.
#[utoipa::path(
    get,
    tags=["query", "video-qualification"],
    path="/get_video_application_form",
    responses(
        (status=200, content((SongBytes = "application/pdf"))),
        (status=401, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, options))]
pub async fn get_video_application_form(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    _auth: Auth,
) -> Result<Response, HttpError> {
    let db = db.get().await.clone();
    let loaded = load_settings(&mut *db.acquire().await?).await?;
    if loaded.settings.mode == Mode::Off {
        return Err(HttpError::NotFound);
    }
    let bytes = match (loaded.settings.form_source, loaded.form_pdf) {
        (Some(FormSource::Bundled), _) => BUNDLED_FORM.to_vec(),
        (Some(FormSource::Uploaded), Some(name)) if is_pdf_name(&name) => {
            tokio::fs::read(options.data_path.join(FORMS_DIR).join(name))
                .await
                .map_err(|_| HttpError::NotFound)?
        }
        _ => return Err(HttpError::NotFound),
    };
    let mut response = (StatusCode::OK, bytes).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/pdf"),
    );
    Ok(response)
}
