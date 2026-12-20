use serde::{Deserialize, Serialize};

/// How an act is performed (Kürformat). Stored as text in `acts.act_format`;
/// not the `ActType`, which is single, pair or group.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
pub enum ActFormat {
    /// Rides on the floor to the uploaded song.
    Live,
    /// A video is played back; the act has no song to upload.
    Video,
}
