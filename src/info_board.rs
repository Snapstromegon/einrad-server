//! Info board states (ADR 0041): what the board shows during a custom entry or
//! a break, put together from a closed set of blocks.

use std::collections::HashSet;

use crate::ids::InfoBoardStateId;

/// The state a custom entry gets if none is chosen. It can't be renamed or
/// deleted, only its mode and blocks changed.
pub const DEFAULT_ENTRY_STATE: &str = "Siegerehrung";
/// The same for a break inside a start block.
pub const DEFAULT_BREAK_STATE: &str = "Countdown";

/// One thing the info board can show. A new one also needs the `CHECK` of
/// `info_board_state_blocks` and the frontend's `BLOCKS`.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    serde::Serialize,
    serde::Deserialize,
    sqlx::Type,
    utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum BoardBlock {
    Clock,
    /// To the end of the break or entry.
    Countdown,
    NextItem,
    RandomPhotos,
    /// The ceremony (Siegerehrung): what the music control shows, so far the
    /// chosen act's Kürfotos; it stands in for the break image.
    Award,
    BreakImage,
}

/// How a state shows its blocks.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    sqlx::Type,
    utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum BoardMode {
    Together,
    /// One block after the other.
    Rotation,
}

/// What the board shows, without the state's name: a name could tell the
/// public what an internal entry is.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, utoipa::ToSchema)]
pub struct BoardState {
    pub id: InfoBoardStateId,
    pub mode: BoardMode,
    /// Only for [`BoardMode::Rotation`].
    pub rotation_seconds: Option<i64>,
    /// In order.
    pub blocks: Vec<BoardBlock>,
    /// The entry's or break's name.
    pub show_name: bool,
    pub show_sidebar: bool,
}

/// Checks a state before it is stored.
pub fn check_state(
    name: &str,
    mode: BoardMode,
    rotation_seconds: Option<i64>,
    blocks: &[BoardBlock],
) -> Result<(), &'static str> {
    if name.trim().is_empty() {
        return Err("Ein Zustand braucht einen Namen.");
    }
    if blocks.is_empty() {
        return Err("Ein Zustand braucht mindestens einen Baustein.");
    }
    if blocks.iter().collect::<HashSet<_>>().len() != blocks.len() {
        return Err("Jeder Baustein kann nur einmal vorkommen.");
    }
    match (mode, rotation_seconds) {
        (BoardMode::Together, None) => Ok(()),
        (BoardMode::Rotation, Some(seconds)) if seconds > 0 => Ok(()),
        (BoardMode::Together, Some(_)) => Err("Nur der Wechsel hat eine Dauer."),
        (BoardMode::Rotation, _) => Err("Der Wechsel braucht eine Dauer in Sekunden."),
    }
}

/// Whether the name belongs to a default state.
#[must_use]
pub fn is_default_state(name: &str) -> bool {
    [DEFAULT_ENTRY_STATE, DEFAULT_BREAK_STATE].contains(&name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_needs_a_name_blocks_and_a_matching_duration() {
        let ok = |mode, seconds, blocks: &[BoardBlock]| check_state("A", mode, seconds, blocks);
        let clock = [BoardBlock::Clock];
        assert!(ok(BoardMode::Together, None, &clock).is_ok());
        assert!(ok(BoardMode::Rotation, Some(10), &clock).is_ok());
        assert!(ok(BoardMode::Together, Some(10), &clock).is_err());
        assert!(ok(BoardMode::Rotation, None, &clock).is_err());
        assert!(ok(BoardMode::Rotation, Some(0), &clock).is_err());
        assert!(ok(BoardMode::Together, None, &[]).is_err());
        assert!(ok(BoardMode::Together, None, &[clock[0], clock[0]]).is_err());
        assert!(check_state(" ", BoardMode::Together, None, &clock).is_err());
    }
}
