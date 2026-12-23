use std::sync::Arc;

use axum::{Extension, Json};
use tracing::instrument;

use crate::{
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::display::InfoBoardViewer},
    kuerfotos::{Kuerfoto, Status},
    player::PlayerHub,
    reloadable_sqlite::ReloadableSqlite,
};

/// The photos the info board shows during an award ceremony: the image URLs of
/// the available Kürfotos of the act chosen in the music control, or none.
#[utoipa::path(
    get,
    tags=["query", "photos"],
    path="/get_shown_kuerfotos",
    responses(
        (status=200, content_type="application/json", body=Vec<String>),
        (status=401, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, options, hub, _viewer))]
pub async fn get_shown_kuerfotos(
    _viewer: InfoBoardViewer,
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    Extension(hub): Extension<Arc<PlayerHub>>,
) -> Result<Json<Vec<String>>, HttpError> {
    let Some(act_id) = hub.shown_kuerfotos().await? else {
        return Ok(Json(vec![]));
    };
    let db = db.get().await.clone();
    let kuerfotos: Vec<Kuerfoto> = sqlx::query_as(
        r#"
        SELECT id, act_id, source_kind, status, error, created_at, original_file
        FROM kuerfotos WHERE act_id = ?
        ORDER BY created_at, id
        "#,
    )
    .bind(act_id)
    .fetch_all(&db)
    .await?;
    Ok(Json(
        kuerfotos
            .into_iter()
            .map(|kuerfoto| kuerfoto.checked(&options.data_path))
            .filter(|kuerfoto| kuerfoto.status == Status::Available)
            .map(|kuerfoto| kuerfoto.image_url)
            .collect(),
    ))
}
