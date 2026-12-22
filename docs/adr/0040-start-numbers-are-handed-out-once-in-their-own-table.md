# Start numbers are handed out once, in their own table

The livestream overlay and the video archive need one event-wide number per act that never changes (#470). An act comes into the plan in many ways: registering, pairing, a group reaching its size, a category or birthdate edit, taking back a withdrawal. A number assigned by the commands that do these would be missed by the next one.

**Publishing the start list numbers every act there is.** Planned acts come first, in planned order, then the others: without a category (e.g. an incomplete group) or withdrawn. So a published start list has no act without a number, and nothing has to happen when one gets a category later. This costs gaps for acts that never start.

**A database trigger numbers every act inserted while the start list is published.** Acts added while it is taken back get theirs, after the existing ones, when it is published again. Numbered acts keep their number.

**The numbers are a table, `start_numbers`, not a column of `acts`.** "Highest plus one" over a column hands a number out again once its act is deleted (a dissolved pair, a deleted rider). The table's `AUTOINCREMENT` key never does, and the row stays without its act. The database also guarantees one number per act.

One competition per database (ADR 0001), so there is nothing to scope the numbers by. Replacing the competition keeps the acts and so their numbers. Backups carry the table; restoring one from before the publication forgets the numbers given since.

**The migration numbers an already published start list in SQL**, as SQL can't call `timeplan::load`: blocks by position; in a block started acts, then hand-ordered ones, then the rest by category and act order; acts in no block last. That is the planned order, except that ties between equal category or act orders may break differently. It repeats that rule once, frozen at this migration.
