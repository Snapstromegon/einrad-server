//! Fee waivers of clubs, riders and acts (#253, see the glossary's Fee
//! waiver): always in full and with a reason, stored as the reason in a
//! `fee_waiver` column. Granting and revoking a waiver writes a payment log
//! entry in the same transaction.
//!
//! Only the pure rules and types live here; `set_fee_waived` owns the SQL
//! (#419).

use crate::bookings::BookingAction;
use crate::ids::{ActId, ClubId, RiderId};
use uuid::Uuid;

/// What a waiver applies to.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum WaiverLevel {
    /// All the club's fees: start fees and jury fee.
    Club,
    /// All the rider's starts.
    Rider,
    /// The act's start, for every rider.
    Act,
}

/// The target of a waiver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Club(ClubId),
    Rider(RiderId),
    Act(ActId),
}

impl Target {
    #[must_use]
    pub fn level(self) -> WaiverLevel {
        match self {
            Target::Club(_) => WaiverLevel::Club,
            Target::Rider(_) => WaiverLevel::Rider,
            Target::Act(_) => WaiverLevel::Act,
        }
    }

    #[must_use]
    pub fn id(self) -> Uuid {
        match self {
            Target::Club(id) => id.0,
            Target::Rider(id) => id.0,
            Target::Act(id) => id.0,
        }
    }
}

/// A club a waiver concerns, by its name at the time.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, utoipa::ToSchema)]
pub struct WaiverClub {
    pub id: ClubId,
    pub name: String,
}

/// A waiver as the payment log records it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, utoipa::ToSchema)]
pub struct FeeWaiver {
    pub level: WaiverLevel,
    pub target_id: Uuid,
    /// The club's or rider's name, or the act's name (its riders' names
    /// without one), at the time.
    pub name: String,
    /// The clubs whose fees it changes: the club itself, the rider's club or
    /// the clubs of the act's riders.
    pub clubs: Vec<WaiverClub>,
    pub reason: String,
}

/// Granting a waiver needs a reason.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("Bitte einen Grund angeben, warum die Gebühr erlassen wird.")]
pub struct ReasonMissing;

/// Trims the reason of a waiver: `None` charges the fees again, a blank
/// reason is an error.
pub fn normalize_reason(reason: Option<&str>) -> Result<Option<&str>, ReasonMissing> {
    match reason.map(str::trim) {
        Some("") => Err(ReasonMissing),
        reason => Ok(reason),
    }
}

/// The log entry for changing a waiver from `current` to `reason`, or `None`
/// if nothing changes. Revoking logs the reason that no longer applies.
#[must_use]
pub fn log_entry(reason: Option<&str>, current: Option<String>) -> Option<(BookingAction, String)> {
    match (reason, current) {
        (Some(reason), _) => Some((BookingAction::Waived, reason.to_string())),
        (None, Some(previous)) => Some((BookingAction::WaiverRevoked, previous)),
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blank_reason_is_missing_and_none_revokes() {
        assert_eq!(normalize_reason(Some("  ")), Err(ReasonMissing));
        assert_eq!(normalize_reason(Some("")), Err(ReasonMissing));
        assert_eq!(
            normalize_reason(Some(" Veranstalter ")),
            Ok(Some("Veranstalter"))
        );
        assert_eq!(normalize_reason(None), Ok(None));
    }

    #[test]
    fn revoking_logs_the_previous_reason_and_nothing_to_revoke_logs_nothing() {
        assert_eq!(
            log_entry(Some("neu"), Some("alt".into())),
            Some((BookingAction::Waived, "neu".to_string()))
        );
        assert_eq!(
            log_entry(None, Some("alt".into())),
            Some((BookingAction::WaiverRevoked, "alt".to_string()))
        );
        assert_eq!(log_entry(None, None), None);
    }
}
