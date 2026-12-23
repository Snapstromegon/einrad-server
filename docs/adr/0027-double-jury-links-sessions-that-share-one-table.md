# Double jury: linked sessions share one table and one set of seat numbers

This refines ADR 0019 and ADR 0020. Two heats can be judged by two juries at the same time while their acts alternate in the start order (A1, A3, A2, A4: A1 and A2 in one heat and category, A3 and A4 in another). The two juries share one physical table, so their seat numbers continue: the first session sits at T1 to T5, the second at T6 to T10. Until now every session numbered its seats from 1 (ADR 0020).

**A double jury (Doppeljury) is an explicit link** between two or more whole jury sessions of the same planned day. The Jury lead sets it in the jury plan. It means "these sessions share one table and one set of seat numbers". The sessions may belong to different units or to the same unit.

**One link per session, at least two sessions.** A session is in at most one double jury. Removing a session or merging it away (ADR 0019) takes it out of its link; a link left with one session is dissolved. Dissolving keeps the assignments with their local seats and clears the offsets.

**The link carries no timing and checks nothing** about act counts or the interleaving. The sessions may have different numbers of acts; the longer one finishes alone. Time prediction follows the acts, not the link: each heat has its own jury (a final's finalists and direct acts are the final's jury, a category without heat its own). An act starts when the floor is free (the previous slot of the block has ended, without judging) and its jury is free (the previous act of the same heat is judged). So the acts of interleaved heats overlap riding and judging. A break waits until the floor and every jury are free, and a block ends, and the next starts, when the floor and every jury of the block are free. A block of one heat predicts as before: judging time stays as planned.

**Seat offset.** Each session in a link stores an offset per task (T, P, A). Seats stay stored as the local number (ADR 0020); the displayed number is local plus offset, for example T6 for local seat 1 with offset 5. The offsets are filled in from the link order (the sum of the needed counts of the preceding sessions) and stay editable. Nothing renumbers when a count changes. Instead, a count or offset change that makes two linked sessions overlap on a seat number is refused.

**Reserve seats take no offset** (ADR 0029). They keep their local number ("Ersatz T1") also in a double jury, and are part neither of the default offsets nor of the overlap check: they are no places in the shared numbering. A reserve still is the judge's one seat in the link.

**The day is checked when the link is saved.** A later timeplan change that moves a linked session to another day leaves the link as it is; the jury plan warns about it.

**A judge sits in one session per double jury.** The rule "once per Durchgang" (ADR 0020) widens to the whole link.

**Deployments stay on the unit** (ADR 0019): a Vorlauf counts 2 per unit even when it is judged in parallel with another. Over-max counts each unit once per judge.

**Permission.** The Jury lead, the same as for editing the jury plan; no new role (ADR 0003).

**Not in the competition file.** A replace drops the links together with the sessions, like the assignments (ADR 0019).

**Published plan.** It shows the continued seat (T6) and a "Doppeljury" marker.

**Alternatives.** Renumbering seats automatically when counts change was rejected: it makes judges look for their seat again, which ADR 0020 avoids by keeping gaps. Giving the link its own timing or an interleaving check was rejected: the Jury lead knows the start order, and the link only has to say which sessions share a table. The timeplan overlaps judging of interleaved heats by itself.

**Future direction, not decided here: overlapping chains.** Groups 1 and 2 start together, group 3 joins when group 1 ends, group 4 when group 2 ends. Seat numbers are table positions, so group 3 can take over the seats of group 1 with offset 0. This needs a model of when a session leaves a table and is out of scope for this ADR.
