use std::sync::Arc;

use axum::{Extension, Json, extract::Query};
use tracing::instrument;

use crate::{
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Auth},
    ids::ActId,
    kuerfotos::Kuerfoto,
    reloadable_sqlite::ReloadableSqlite,
    roles::Permission,
};

#[derive(Debug, serde::Deserialize, utoipa::IntoParams)]
pub struct ListKuerfotosQuery {
    /// Without it, the Kürfotos of all acts.
    act_id: Option<ActId>,
}

/// The Kürfotos of an act, or of all acts, oldest first: an act's are an
/// unordered set, so the order only keeps the list stable. Needs the permission to see the
/// unpublished startlist or to control the music.
#[utoipa::path(
    get,
    tags=["query", "photos"],
    path="/list_kuerfotos",
    params(ListKuerfotosQuery),
    responses(
        (status=200, content_type="application/json", body=Vec<Kuerfoto>),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, options))]
pub async fn list_kuerfotos(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    auth: Auth,
    Query(query): Query<ListKuerfotosQuery>,
) -> Result<Json<Vec<Kuerfoto>>, HttpError> {
    if !(auth.can(Permission::ViewUnpublishedStartlist) || auth.can(Permission::ControlMusic)) {
        return Err(HttpError::ForbiddenMessage(
            "Dafür fehlt die Berechtigung.".to_owned(),
        ));
    }
    let db = db.get().await.clone();
    let kuerfotos: Vec<Kuerfoto> = sqlx::query_as(
        r#"
        SELECT id, act_id, source_kind, status, error, created_at, original_file
        FROM kuerfotos WHERE ?1 IS NULL OR act_id = ?1
        ORDER BY created_at, id
        "#,
    )
    .bind(query.act_id)
    .fetch_all(&db)
    .await?;
    Ok(Json(
        kuerfotos
            .into_iter()
            .map(|kuerfoto| kuerfoto.checked(&options.data_path))
            .collect(),
    ))
}
