//! Paired displays (#591): venue screens that show the info board without a
//! login. A board gets a pairing code, a user with `ControlMusic` confirms it,
//! and the board's next poll turns it into a device token in an HttpOnly
//! cookie. Only SHA-256 hashes of the secrets are stored.

use sha2::{Digest, Sha256};
use time::{Date, Duration, OffsetDateTime, UtcOffset};

/// The board's pairing secret, until the code is claimed.
pub const PAIRING_COOKIE: &str = "display_pairing";
/// The paired display's device token.
pub const DEVICE_COOKIE: &str = "display";

/// How long a pairing code can be confirmed and claimed.
pub const CODE_VALIDITY: Duration = Duration::hours(24);
/// A display seen within this long counts as online.
pub const ONLINE_WITHIN: Duration = Duration::seconds(20);
/// Polls update `last_seen_at` at most this often.
pub const LAST_SEEN_EVERY: Duration = Duration::seconds(10);

/// Now in UTC, in whole seconds: stored timestamps compare as text only if
/// they all have the same width.
#[must_use]
pub fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc().replace_nanosecond(0).unwrap()
}

/// The last day a display is valid for a competition ending on `end_date`:
/// the day after it.
#[must_use]
pub fn last_valid_day(end_date: Date) -> Date {
    end_date.saturating_add(Duration::days(1))
}

/// When a display stops being valid: the end of [`last_valid_day`] in the
/// server's local offset (`crate::db_backup::local_offset()`).
#[must_use]
pub fn valid_until(end_date: Date, offset: UtcOffset) -> OffsetDateTime {
    // shortcut: validity follows the current competition, so an old display becomes valid again once a newer competition exists; add displays.competition_id with #370 (multi-event)
    last_valid_day(end_date)
        .saturating_add(Duration::days(1))
        .midnight()
        .assume_offset(offset)
}

/// The hash stored for a device token or pairing secret.
#[must_use]
pub fn hash_secret(secret: &str) -> Vec<u8> {
    Sha256::digest(secret.as_bytes()).to_vec()
}

/// A new random device token or pairing secret (256 bits, hex).
#[must_use]
pub fn random_secret() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("the system has no source of randomness");
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A random six-digit pairing PIN. Whether it is taken is up to the database.
#[must_use]
pub fn random_pin() -> String {
    let mut bytes = [0u8; 4];
    getrandom::fill(&mut bytes).expect("the system has no source of randomness");
    // The modulo bias (about 1 in 4300) doesn't matter for a one-time PIN.
    format!("{:06}", u32::from_le_bytes(bytes) % 1_000_000)
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::{date, datetime};

    #[test]
    fn a_display_is_valid_until_the_end_of_the_day_after_the_last_day() {
        let end = date!(2027 - 06 - 06);
        assert_eq!(last_valid_day(end), date!(2027 - 06 - 07));
        let until = valid_until(end, UtcOffset::UTC);
        assert_eq!(until, datetime!(2027-06-08 0:00 UTC));
        assert!(datetime!(2027-06-07 23:59:59 UTC) < until);
    }

    #[test]
    fn the_validity_ends_at_local_midnight() {
        let plus_two = UtcOffset::from_hms(2, 0, 0).unwrap();
        assert_eq!(
            valid_until(date!(2027 - 06 - 06), plus_two),
            datetime!(2027-06-07 22:00 UTC)
        );
    }

    #[test]
    fn the_validity_rolls_over_month_ends() {
        assert_eq!(
            valid_until(date!(2027 - 06 - 30), UtcOffset::UTC),
            datetime!(2027-07-02 0:00 UTC)
        );
    }

    #[test]
    fn secrets_hash_to_32_stable_bytes_and_differ() {
        assert_eq!(hash_secret("a").len(), 32);
        assert_eq!(hash_secret("a"), hash_secret("a"));
        assert_ne!(hash_secret("a"), hash_secret("b"));
        assert_eq!(random_secret().len(), 64);
        assert_ne!(random_secret(), random_secret());
    }

    #[test]
    fn a_pin_has_six_digits() {
        for _ in 0..100 {
            let pin = random_pin();
            assert_eq!(pin.len(), 6);
            assert!(pin.bytes().all(|b| b.is_ascii_digit()), "{pin}");
        }
    }
}
