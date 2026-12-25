//! Rules of moving and deleting timeplan entries. A day's first entry with an
//! earliest start "opens" that day; the start stays with the day, not with the
//! entry. Days are German ones (the system only targets Germany for now).

use time::OffsetDateTime;

use super::Entry;

/// What the rules need of an entry.
#[derive(Debug, Clone, Copy)]
pub struct Row {
    pub id: i64,
    pub start: Option<OffsetDateTime>,
    /// Its predicted status is no longer "Planned".
    pub begun: bool,
    pub merged_into: Option<i64>,
}

impl From<&Entry> for Row {
    fn from(entry: &Entry) -> Self {
        Self {
            id: entry.id,
            start: entry.earliest_start_time,
            begun: entry.started_at.is_some() || entry.ended_at.is_some(),
            merged_into: entry.merged_into,
        }
    }
}

/// What a move writes.
#[derive(Debug, PartialEq, Eq)]
pub struct Move {
    /// Every entry in its new order.
    pub order: Vec<i64>,
    /// The entries with a new earliest start.
    pub starts: Vec<(i64, Option<OffsetDateTime>)>,
}

pub const GONE: &str = "Der Eintrag ist nicht mehr da.";
pub const FIXED: &str = "Begonnenes bleibt, wo es ist.";

/// The order of all entries, given the order of those that show: blocks
/// merged into another follow right behind that one.
pub fn with_merged(shown: &[i64], rows: &[Row]) -> Vec<i64> {
    shown
        .iter()
        .flat_map(|&id| {
            let merged = rows.iter().filter(move |r| r.merged_into == Some(id));
            std::iter::once(id).chain(merged.map(|r| r.id))
        })
        .collect()
}

fn day(start: OffsetDateTime) -> jiff::civil::Date {
    jiff::Timestamp::from_second(start.unix_timestamp())
        .expect("a time jiff can hold")
        .in_tz("Europe/Berlin")
        .expect("bundled time zone")
        .date()
}

/// Whether the earliest start of `rows[index]` is the one its day begins with.
fn opens_day(rows: &[Row], index: usize) -> bool {
    rows.get(index).and_then(|r| r.start).is_some_and(|start| {
        !rows[..index]
            .iter()
            .any(|r| r.start.is_some_and(|s| day(s) == day(start)))
    })
}

/// The earliest start the moved entry has at its new place, behind `ahead`:
/// the day's if it opens one, else its own only on the same day.
fn moved_start(
    own: Option<OffsetDateTime>,
    ahead: &[Row],
    behind: Option<&Row>,
    opens: bool,
) -> Option<OffsetDateTime> {
    let behind = behind.and_then(|r| r.start);
    if opens && behind.is_some() {
        return behind;
    }
    if ahead.is_empty() {
        // The first entry needs a start, or nothing has a time; a later one
        // than the first had would shift the whole event.
        return [own, behind].into_iter().flatten().min();
    }
    let days = ahead.iter().rev().find_map(|r| r.start);
    own.filter(|&own| days.is_some_and(|d| day(own) == day(d)))
}

/// Puts entry `id` in front of `before`, or at the end. In front of a day's
/// first entry it goes to the end of the day before, unless it `opens` that
/// day. `None` if that changes nothing.
pub fn move_entry(
    rows: &[Row],
    id: i64,
    before: Option<i64>,
    opens: bool,
) -> Result<Option<Move>, &'static str> {
    let entries: Vec<Row> = rows
        .iter()
        .filter(|r| r.merged_into.is_none())
        .copied()
        .collect();
    let index_of = |id| entries.iter().position(|r| r.id == id).ok_or(GONE);
    let from = index_of(id)?;
    let mut to = match before {
        Some(before) => index_of(before)?,
        None => entries.len() - 1,
    };
    if before.is_some() && from < to {
        to -= 1;
    }
    if from != to && entries[from.min(to)..=from.max(to)].iter().any(|r| r.begun) {
        return Err(FIXED);
    }
    let entry = entries[from];
    // Its day's start stays where it was: the next one takes it over.
    let heir = entries
        .get(from + 1)
        .filter(|next| next.start.is_none() && opens_day(&entries, from))
        .map(|next| next.id);
    let mut rest = entries.clone();
    rest.remove(from);
    if let Some(next) = rest.iter_mut().find(|r| Some(r.id) == heir) {
        next.start = entry.start;
    }
    let behind = rest.get(to);
    let new_day = opens
        && behind.is_some_and(|behind| {
            entries
                .iter()
                .position(|r| r.id == behind.id)
                .is_some_and(|i| opens_day(&entries, i))
        });
    // Staying in place, a day's first entry only leaves it when asked to.
    if from == to && !new_day && opens_day(&entries, from) {
        return Ok(None);
    }
    // A start handed on is no longer the entry's own.
    let own = entry.start.filter(|_| heir.is_none());
    let start = moved_start(own, &rest[..to], behind, new_day);
    if from == to && start == entry.start {
        return Ok(None);
    }
    if entry.begun {
        return Err(FIXED);
    }
    let mut shown: Vec<i64> = rest.iter().map(|r| r.id).collect();
    shown.insert(to, id);
    let mut starts: Vec<_> = heir.map(|heir| (heir, entry.start)).into_iter().collect();
    if start != entry.start {
        starts.push((id, start));
    }
    Ok(Some(Move {
        order: with_merged(&shown, rows),
        starts,
    }))
}

/// The entry that takes over the earliest start when entry `id` is deleted, if
/// its day begins with it.
pub fn heir_of_start(rows: &[Row], id: i64) -> Option<i64> {
    // Blocks combined into it show again once it is gone.
    let staying: Vec<Row> = rows
        .iter()
        .filter(|r| r.merged_into.is_none_or(|into| into == id))
        .copied()
        .collect();
    let index = staying.iter().position(|r| r.id == id)?;
    let mut first = index;
    while first > 0 && staying[first - 1].merged_into == Some(id) {
        first -= 1;
    }
    // The first of its partners in front of it, else whatever follows.
    let heir = staying.get(if first < index { first } else { index + 1 })?;
    (opens_day(&staying, index) && heir.start.is_none()).then_some(heir.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    const DAY1: OffsetDateTime = datetime!(2027-02-12 09:00 +1);
    const DAY2: OffsetDateTime = datetime!(2027-02-13 09:00 +1);
    const DAY3: OffsetDateTime = datetime!(2027-02-14 09:00 +1);

    fn row(id: i64, start: Option<OffsetDateTime>) -> Row {
        Row {
            id,
            start,
            begun: false,
            merged_into: None,
        }
    }

    fn three() -> Vec<Row> {
        vec![row(1, Some(DAY1)), row(2, None), row(3, None)]
    }

    fn two_days() -> Vec<Row> {
        let mut rows = three();
        rows.extend([row(4, Some(DAY2)), row(5, None)]);
        rows
    }

    fn moved(rows: &[Row], id: i64, before: Option<i64>, opens: bool) -> Move {
        move_entry(rows, id, before, opens).unwrap().unwrap()
    }

    #[test]
    fn moves_to_the_end() {
        let m = moved(&three(), 2, None, false);
        assert_eq!(m.order, [1, 3, 2]);
        assert_eq!(m.starts, []);
    }

    #[test]
    fn in_front_of_itself_or_where_it_is_does_nothing() {
        for before in [2, 3] {
            assert_eq!(move_entry(&three(), 2, Some(before), false), Ok(None));
        }
    }

    #[test]
    fn a_new_first_entry_takes_the_earliest_start_over() {
        let m = moved(&three(), 3, Some(1), false);
        assert_eq!(m.order, [3, 1, 2]);
        assert_eq!(m.starts, [(3, Some(DAY1))]);
    }

    #[test]
    fn a_days_first_entry_leaves_its_start_to_the_next_one() {
        let m = moved(&two_days(), 4, Some(2), false);
        assert_eq!(m.order, [1, 4, 2, 3, 5]);
        assert_eq!(m.starts, [(5, Some(DAY2)), (4, None)]);
    }

    #[test]
    fn the_first_entry_hands_its_start_on_when_it_moves_away() {
        let m = moved(&three(), 1, None, false);
        assert_eq!(m.order, [2, 3, 1]);
        assert_eq!(m.starts, [(2, Some(DAY1)), (1, None)]);
    }

    #[test]
    fn going_down_it_takes_a_later_days_start() {
        let mut rows = three();
        rows.push(row(5, Some(DAY2)));
        let m = moved(&rows, 2, Some(5), true);
        assert_eq!(m.order, [1, 3, 2, 5]);
        assert_eq!(m.starts, [(2, Some(DAY2))]);
    }

    #[test]
    fn in_front_of_a_days_first_entry_it_ends_the_day_before() {
        let m = moved(&two_days(), 5, Some(4), false);
        assert_eq!(m.order, [1, 2, 3, 5, 4]);
        assert_eq!(m.starts, []);
    }

    #[test]
    fn opening_a_day_takes_over_the_days_start() {
        // It already sits there: only the start changes.
        let m = moved(&two_days(), 3, Some(4), true);
        assert_eq!(m.order, [1, 2, 3, 4, 5]);
        assert_eq!(m.starts, [(3, Some(DAY2))]);
    }

    #[test]
    fn a_later_start_on_the_same_day_is_not_taken_over() {
        let mut rows = three();
        rows.push(row(4, Some(datetime!(2027-02-12 14:00 +1))));
        let m = moved(&rows, 2, Some(4), true);
        assert_eq!(m.order, [1, 3, 2, 4]);
        assert_eq!(m.starts, []);
    }

    #[test]
    fn a_days_first_entry_moved_to_the_day_before_drops_its_start() {
        // Behind its successor's place nothing changes, but the day does.
        let m = moved(&two_days(), 4, Some(3), false);
        assert_eq!(m.starts, [(5, Some(DAY2)), (4, None)]);
    }

    #[test]
    fn asked_to_open_its_own_day_a_days_first_entry_stays() {
        assert_eq!(move_entry(&two_days(), 4, Some(5), true), Ok(None));
    }

    #[test]
    fn a_days_only_entry_takes_the_start_of_the_day_it_opens() {
        let rows = [
            row(1, Some(DAY1)),
            row(2, None),
            row(3, Some(DAY2)),
            row(4, Some(DAY3)),
        ];
        let m = moved(&rows, 3, Some(4), true);
        assert_eq!(m.starts, [(3, Some(DAY3))]);
    }

    #[test]
    fn a_new_first_entry_from_a_later_day_takes_the_first_days_start() {
        let rows = [
            row(1, Some(DAY1)),
            row(2, None),
            row(3, Some(DAY2)),
            row(4, Some(datetime!(2027-02-13 17:00 +1))),
        ];
        let m = moved(&rows, 4, Some(1), false);
        assert_eq!(m.order, [4, 1, 2, 3]);
        assert_eq!(m.starts, [(4, Some(DAY1))]);
    }

    #[test]
    fn days_are_german_ones() {
        // 00:30 German time is still the evening before in UTC.
        let night = datetime!(2027-02-12 23:30 UTC);
        let rows = [row(1, Some(DAY2)), row(2, None), row(3, Some(night))];
        assert!(!opens_day(&rows, 2));
    }

    #[test]
    fn what_has_begun_stays_and_nothing_passes_it() {
        let mut begun = three();
        begun[0].begun = true;
        assert_eq!(move_entry(&begun, 1, None, false), Err(FIXED));
        assert_eq!(move_entry(&begun, 3, Some(1), false), Err(FIXED));
        assert!(move_entry(&begun, 3, Some(2), false).unwrap().is_some());
    }

    #[test]
    fn blocks_combined_into_another_one_move_with_it() {
        let mut rows = three();
        rows[1].merged_into = Some(1);
        let m = moved(&rows, 3, Some(1), false);
        assert_eq!(m.order, [3, 1, 2]);
    }

    #[test]
    fn an_entry_deleted_meanwhile_is_refused() {
        assert_eq!(move_entry(&three(), 9, None, false), Err(GONE));
        assert_eq!(move_entry(&three(), 1, Some(9), false), Err(GONE));
    }

    #[test]
    fn deleting_a_days_first_entry_hands_its_start_on() {
        assert_eq!(heir_of_start(&three(), 1), Some(2));
        assert_eq!(heir_of_start(&two_days(), 4), Some(5));
        assert_eq!(heir_of_start(&three(), 2), None);
    }

    #[test]
    fn a_combined_block_that_is_first_hands_its_start_to_its_partner() {
        // The partner shows again once the head is gone, wherever it is stored.
        for order in [[1, 2, 3], [2, 1, 3]] {
            let rows = order.map(|id| Row {
                merged_into: (id == 2).then_some(1),
                ..row(id, (id == 1).then_some(DAY1))
            });
            assert_eq!(heir_of_start(&rows, 1), Some(2));
        }
    }
}
