# Juries may be split into sessions by age group; registration stays per unit

This refines ADR 0016. A jury unit (the Vorlauf of a heat, or a final) was judged by one jury. At a competition with many age groups in one heat or final, the jury lead wants several juries for it, one per age group or per set of age groups (#386). The unit stays the thing clubs and judges see; the jury lead splits it into **jury sessions** (Jurydurchgänge).

**Registration stays per unit.** Judges register for a heat's Vorlauf or a final as before, and the club portal never shows or asks for a session. Only the jury plan knows sessions, and only the jury lead sets them up. Deployments (Einsätze) stay on the unit.

**One default session per unit.** Every heat and final has at least one session, created with it. The default session holds all the unit's categories, so an unsplit unit behaves exactly as before. A unit without categories keeps one empty session and cannot be split.

**The jury lead splits.** Each category of a unit is in exactly one session of that unit. A category is in a heat and in the finals the heat feeds, so the membership is stored per unit (`jury_session_categories` with the unit and the category as its key). A final's categories are the categories of the heats that feed it.

**Orphan rule.** A category that joins a unit after the split (a new category, a heat edit) has no row yet and belongs to the unit's first session, the oldest by id. A stored row of a category that has left the unit is stale and ignored. The next save of the split writes the complete membership. Because of this rule a new unit needs no category rows for its default session.

**Needed counts inherit.** A session's needed technical, performance and dismount judges are NULL (inherit the unit's, live) or an override. The unit's `jury_needed_*` stay the default.

**Assignments move to the session and get an id.** `jury_assignments` references its session and has an id of its own, which the merge flow needs. The key is unique per (judge, session): a judge may sit in several sessions of a unit, one task per session. The unit stays denormalised on the assignment for queries.

**Over-max counts a unit once per judge** (#383): a judge in two sessions of one unit uses one deployment's worth of their maximum, not two.

**A session is named by its categories**: their names joined by ", " (for example `EMU23, EMU30`). A unit with a single session shows no label, so unsplit units read as before. The order of a unit's sessions is derived, never stored: a final's by category `order`, then name (a final has no per-category timeplan position); a heat's by its categories' first timeplan block, then category `order`, then name.

**Re-merging.** When sessions are merged the jury lead keeps individual assignments, not whole sessions: the merge lists every assignment of the sessions being merged, including those of a session that stays, the ticked ones end up in the merged session on the seat shown (ADR 0020), the others are deleted. Absences of the removed sessions are listed as to be deleted. The client names both sets, and for each deletion why (unwanted, absent, a duplicate of a judge in the merged session, or no free seat). If the sets are not exactly the current assignments, or a reason no longer holds (someone changed the plan meanwhile, or the client never loaded it), the server refuses and writes nothing. A judge may not end up twice in the target.

**Migration.** Every existing heat and final gets one session holding all its categories, and the existing assignments move into it; session and assignment ids are minted as UUIDv7 in SQL (ADR 0018), the random bits from the database's random source. The down migration merges the sessions: for a judge in several sessions of a unit the assignment of the oldest session wins and the others are dropped.

**Competition file.** Sessions are defined per heat and final in the file (`[[heats.jury_sessions]]`, `[[finals.jury_sessions]]`): the categories of the session by name and optional `needed_technical`, `needed_performance`, `needed_dismounts` overrides. A heat's or final's list must hold each of its categories exactly once (a final's are those of the heats filling its slots); a unit without categories cannot be split. An absent or empty list is the one default session. The export writes the list only for a unit that is split or has an override, so unsplit units read as before. An import applies it on create and on replace. The order in the file is not significant, the app derives it. Assignments and the jury lead's later changes are not in the file: a replace stays delete-and-reinsert, so it deletes and recreates every heat, final and session (and with them the assignments) from the file. A file that differs from the database only in the sessions counts as a change.
