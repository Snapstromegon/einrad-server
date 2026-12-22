// Start page: the mockups and the data they would need.
{
  const NEW = [
    ["event_days", "new", ["id", "date", "opens_at, closes_at"], "One plan per day. Every timeplan entry belongs to a day."],
    ["halls", "new", ["id", "name", "position"], "Halls and areas such as food or entrance."],
    ["timeplan_rows", "new", ["id", "hall_id", "kind (main, free, warm-up, shifts)", "name, position", "internal"], "Rows inside a hall, the same on all days. Today's plan becomes the main row. Folding is a per-user setting, not data."],
    ["timeplan", "", ["id", "kind", "category_id / final_id", "label, duration_seconds", "earliest_start_time", "+ day_id, row_id", "+ fixed_start_time", "+ min_duration_seconds", "+ purpose (break, buffer, award, warm-up, meeting, shift)", "+ club_id, act_id (dedicated slot)", "+ planned_start (published baseline)"], "Halls, hard fixed times, buffers and club slots become fields of an entry."],
    ["timeplan_links", "new", ["from_entry or from_act", "to_entry", "edge (after end, ends before start)", "lag_seconds", "reason"], "Dependencies: a slot ends 20 min before a start, a final waits for its ranking."],
    ["timeplan_markers", "new", ["kind (note, deadline, photo, video, stream, social)", "text", "at, or timeplan_id + offset_seconds"], "Markers at a clock time, or tied to an entry so they move with it."],
    ["jury_session_links (double jury, exists)", "", ["sessions and seat offsets, as today", "+ the timeplan entries it links", "+ overlapping_judging", "+ table and order per session (chains, ABABCBC)", "+ warm-up group, minutes and position (at the start in turn, or before its first act)"], "Today the link carries no timing (ADR 0027). Every category keeps its own timeplan entry; the link would add their shared order, which changes that decision."],
    ["positions", "new", ["id", "timeplan_row_id", "name", "roles (granted to who works there)"], "Where people work. Shown as a shift row in the timeplan."],
    ["shifts", "new", ["id", "position_id, day_id", "label, starts_at, ends_at", "people_needed"], "Its own table, because shifts run by the clock and never move with the delay."],
    ["helpers", "new", ["id", "name", "user_id (empty: only a name)"], "The helper list. Linking an account later keeps all assignments."],
    ["jobs", "new", ["id", "position_id (optional)", "title", "due_at, or timeplan_id + offset_seconds", "done_at, done_by"], "One-off work. Not called task: in the glossary that is what a judge scores."],
    ["assignments", "new", ["helper_id", "shift_id or job_id"], "Roles from the plan are derived from here and have no end date. Removing the assignment removes the role."],
    ["paired_devices (today: paired displays)", "", ["name, pairing code and secret, as today", "+ kind (info board, music player, screen, position)", "+ position_id", "+ label, place", "+ locked_at, last_seen_at", "+ current_helper_id, handover_note"], "The pairing exists; a device would get the roles of its position."],
    ["device_log", "new", ["device_id, helper_id", "action, at"], "Who did what on a shared device."],
    ["messages", "new", ["from_role or from_position_id, sent_by", "text", "urgency (now, soon, filler)", "valid_until", "info_only, edited_at, withdrawn_at", "source (missing check-in, song or judge)"], "What a team wants said or known."],
    ["message_recipients", "new", ["message_id", "role or position_id", "done_at (announced or done, may repeat)"], "One row per receiver, so each has its own status."],
    ["jury_ready", "new", ["act_id", "ready_at"], "The jury lead says the jury is ready for this act. Moderation and music read it."],
    ["moderation_ready", "new", ["act_id", "ready_at"], "The same for moderation, read by the music desk."],
    ["awards", "new", ["id", "timeplan_id (the ceremony)", "category_id / final_id, or label", "position"], "What a ceremony awards, planned before the results exist."],
    ["events (settings)", "", ["+ award_order (e.g. 3, 2, 1)"], "One order of places for all ceremonies."],
    ["award_places", "new", ["award_id, place", "with_music", "act_id (empty: still open)", "called_at"], "One row per awarded place. “Weiter” calls them one after another."],
    ["acts", "", ["performance format (live, video), as today", "+ highlight_seconds (where the award music starts)"], "Video acts exist today. The highlight is new; without it the loudest part is used."],
    ["announcement_plan", "new", ["message_id", "position", "done_at", "cleared_at"], "What moderation picked for the next block. Struck items stay until cleared."],
  ];
  const ORDER = [1, "1v", "1r", 12, 13, 14, 15, 17, 9, 18, 10, 11, 6, 5, 7, 8];
  C.uebersicht = {
    name: "All mockups",
    view: () => html`<div class="head"><h1>Timeplan redesign: mockups, round 12</h1></div><div class="page ov">
      <p class="lead">All of them run on the same simulated weekend, live on the Saturday, which opens at 11:48 already running late. Edits, delay and undo carry over from one mockup to the next. Tell me what you like by its code, for example “1B with 5C”.</p>
      <ol>${Object.entries(C).filter(([, c]) => c.n).sort(([, a], [, b]) => ORDER.indexOf(a.n) - ORDER.indexOf(b.n)).map(([k, c]) => html`<li><a href="#${k}"><b class="no num">${c.n}</b><span><h2>${c.name}</h2><p>${c.q}</p></span></a><details><summary>${c.f.length} features</summary><dl>${c.f.map(([i, t]) => html`<dt>${i}</dt><dd>${t}</dd>`)}</dl></details></li>`)}</ol>
      <section class="panel"><h2>Compared with today</h2><p><a href="#vergleich">What today's views have and the mockups don't</a></p></section>
      <section class="panel"><h2>The black bar at the bottom</h2><p>It belongs to the prototype, not to any design. It pauses the clock, changes its speed, loses 5 minutes, jumps an hour ahead, undoes and resets. Acts start and end by themselves until you open 15, where you start them by hand; “Auto / By hand” switches it. To see the double jury live, press the hour jump three times.</p></section>
      <h2 style="margin:26px 0 4px">Data these ideas would need</h2><p class="muted">Proposal compared with today's schema. New tables and columns are highlighted.</p>
      <div class="dm">${NEW.map(([n, s, cols, why]) => html`<section class="panel ${s}"><h3>${n}${s ? html` <span class="chip ok">new</span>` : nothing}</h3><ul>${cols.map((c) => html`<li class=${s || c.startsWith("+") ? "add" : ""}>${c}</li>`)}</ul><p class="small">${why}</p></section>`)}</div></div>`,
  };
}
