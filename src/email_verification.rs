//! Where a user's email address stands (`users.email_verification`).

/// `Skipped` is a user who registered while no SMTP was set (ADR 0033): no
/// verification mail could be sent, so none is pending.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, sqlx::Type, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
pub enum EmailVerification {
    Pending,
    Verified,
    Skipped,
}

impl EmailVerification {
    /// The name in the API and the `status` label of the users metric.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Verified => "verified",
            Self::Skipped => "skipped",
        }
    }
}
