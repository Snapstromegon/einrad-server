# Reserve seats and absence: planned stand-ins per Durchgang, absent assignments stay as history

This extends ADR 0020. The jury lead plans **reserve judges** per Durchgang and task who can be pulled in when a planned judge is missing on the day (#497). (The issue called this ADR 0027, a number the double jury ADR already had.)

**A reserve occupies a reserve seat**, numbered apart from the regular seats of its task and labelled "Ersatz" (Ersatz T1, Ersatz P2). The ADR 0020 rules carry over: a seat is unique per (Durchgang, task, reserve flag, seat), gaps stay, nothing is renumbered, assigning takes the chosen or the lowest free reserve seat, and a taken or non-existing one is refused. A judge sits once per Durchgang, so a reserve cannot also hold a regular seat there; eligibility (training) is the same as for regular seats.

**The reserve count is a unit default plus an optional per-Durchgang override**, the same shape as the needed count. Built in, a unit plans 1 reserve per task; 0 means none. The competition file carries them as optional fields (`jury_reserve_*` on heats and finals, `reserve_*` on a `jury_sessions` entry); an absent field is the built-in default, and only differing values are exported. Lowering a reserve count is refused (409) while a reserve seat above it is occupied, like lowering a needed count.

**Absence is a flag on the assignment** (`absent`), per Durchgang, for any assignment, reserves included. An absent row stays as history, but no longer occupies its seat or its judge: both uniqueness rules (seat, and judge per Durchgang) only cover rows that are not absent, which is why they are partial unique indexes. An absent row is left out of the published plan, produces no ride warning and no counted load, and does not block seating the judge or the seat again. Taking the mark back is refused (409) if the seat is taken, no longer exists, or the judge sits elsewhere in the Durchgang. Removing a judge from a Durchgang removes the active row, else the absent history.

**"Fehlt → Ersatz einsetzen" is one transaction** (`substitute_reserve`): the judge of a regular seat is marked absent and a reserve moves into that seat; the reserve seat becomes free again. The reserve is named, else the lowest reserve seat of the same task; one of another task may take the seat if it may judge it. Moving, swapping and replacing between regular and reserve seats work through `seat_judge` with a `reserve` flag.

**Plan and warnings.** The published plan lists reserves as "Ersatz" entries, grouped per judge like the other assignments (#388). An empty reserve seat is only an informational note ("Ersatz T unbesetzt"); an empty regular seat stays a warning, also after an absence. The jury lead's plan additionally lists absent rows; the public and club plans never do.

**Merging Durchgänge** keeps a kept reserve on a reserve seat of the target (its seat, else the lowest free one, refused if there is none within the target's reserve count); absent rows of a removed Durchgang are deleted with it.

**Migration.** Up: columns with default 1 on heats and finals, nullable overrides on jury sessions, the `reserve` and `absent` flags (false) on assignments, the partial unique indexes and the extended `view_jury_unit`; no reserve assignments are created. Down: deletes reserve and absent rows, keeps the regular assignments, drops the columns and restores the old indexes and view.

**Out of scope:** fee or credit changes on absence (credit follows registration; the organizer overrides manually), mails when a reserve is pulled in, absences on public or live screens, and ride-conflict checks for finals (#408).
