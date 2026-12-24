use std::sync::Arc;

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    colors,
    competition::{Competition, upsert_competition},
    config::{Branding, CompetitionConfig, is_valid_iban},
    http_server::{
        ClientError, HttpError,
        extractor::auth::Granted,
        routes::command::test_photo_source::{PhotoForm, filled, photo_form, usable_login},
    },
    photos::{Photos, PhotosLogin, PhotosSettings, current_settings},
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct EditCompetitionBody {
    /// The new settings; the id is ignored, it never changes.
    competition: Competition,
    /// Where the info board's photos come from: a typed source (without a
    /// password the stored one stays for the same server and user, or share
    /// link) or a saved login. Neither turns them off.
    photos: Option<PhotosSettings>,
    photos_login: Option<PhotosLogin>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct EditCompetitionResponse {
    /// Problems that don't stop the save, e.g. an invalid IBAN.
    warnings: Vec<String>,
}

/// Changes the competition's settings, also while the registration is open
/// (ADR 0005). Validated like the competition file; applies right away. The
/// categories' birthday bounds follow the determining day, as they're derived
/// from it. A system login as the photo source needs the system admin, unless
/// it is the one already set. Admin.
#[utoipa::path(
    post,
    tags=["command", "competition"],
    path="/edit_competition",
    request_body=EditCompetitionBody,
    responses(
        (status=200, content_type="application/json", body=EditCompetitionResponse),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, photos, body))]
#[axum::debug_handler]
pub async fn edit_competition(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(photos): Extension<Arc<Photos>>,
    auth: Granted<permit::ManageCompetition>,
    Json(body): Json<EditCompetitionBody>,
) -> Result<Json<EditCompetitionResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut transaction = begin_write(&db).await?;
    let current = Competition::current(&mut *transaction)
        .await?
        .ok_or(HttpError::NotFound)?;
    let PhotoForm {
        photos: typed,
        login,
        warning,
    } = photo_form(body.photos, body.photos_login, current.photos.as_ref())?;
    if let Some(login) = &login
        && current.photos_login.as_ref() != Some(login)
    {
        usable_login(&mut transaction, &auth, login).await?;
    }
    let edited = body.competition;
    let mut warnings: Vec<String> = warning.into_iter().map(Into::into).collect();
    let competition = Competition {
        id: current.id,
        name: edited.name.trim().to_string(),
        location: edited.location.trim().to_string(),
        venue: filled(edited.venue),
        contact_email: filled(edited.contact_email),
        announcement_url: filled(edited.announcement_url),
        photos_url: filled(edited.photos_url),
        payment_account_holder: filled(edited.payment_account_holder),
        payment_iban: filled(edited.payment_iban),
        payment_bic: filled(edited.payment_bic),
        payment_reference: filled(edited.payment_reference),
        photos: typed,
        photos_login: login,
        ..edited
    };
    let config = CompetitionConfig::from(&competition);
    config.validate().map_err(HttpError::ErrorMessages)?;
    upsert_competition(&mut *transaction, &config).await?;
    // Not part of the competition file, so not of the upsert.
    let (profile_id, folder) = competition
        .photos_login
        .as_ref()
        .map(|login| (login.profile_id, login.folder.as_str()))
        .unzip();
    sqlx::query!(
        "UPDATE competition SET photos_profile_id = ?, photos_folder = ? WHERE id = ?",
        profile_id,
        folder,
        competition.id
    )
    .execute(&mut *transaction)
    .await?;
    // The form sets both colors; `None` is the default (ADR 0009).
    colors::write(
        &mut *transaction,
        &competition.id,
        &Branding::set_or_reset(competition.primary_color.clone()),
        &Branding::set_or_reset(competition.secondary_color.clone()),
    )
    .await?;
    transaction.commit().await?;
    info!("Edited competition {}", competition.id);
    photos.configure(current_settings(&db).await?.as_ref());

    if let Some(iban) = &competition.payment_iban
        && !is_valid_iban(iban)
    {
        warnings.push(format!(
            "Die IBAN {iban} ist ungültig; die Vereine bekommen keinen Zahlungs-QR-Code."
        ));
    }
    Ok(Json(EditCompetitionResponse { warnings }))
}
