// What today's real views can do that the mockups cannot, from reading the code of both.
{
  // [level, what, where it belongs]. must: an event cannot run without it, should: people would miss it, keep: today's view stays for this.
  const L = { must: ["Must have", "bad"], should: ["Would be missed", "warn"], keep: ["Today's view stays", ""] };
  const GAPS = [
    ["Timeplan editor", "/admin-timeplan", "1, 1v, 12 and 8", [
      ["should", "“Fotos” switch per entry: show random photos on the info board", "Editor"],
      ["should", "Marks for “Vorlauf entfällt”, manually changed order and acts from another category", "1 and 1v"],
      ["should", "Actual start and end next to planned and predicted times for each act", "5 has it per category"],
      ["should", "Reset the running order to the automatic one (only double juries can be re-sorted)", "Editor"],
      ["should", "Loading, offline and failed-save states", "Everywhere"],
    ]],
    ["Moderation", "/admin-moderation", "9", [
      ["should", "Original time next to the new one for each upcoming act (the popup shows it per entry)", "9"],
      ["should", "Members of a group listed by club, with substitutes marked", "9 and 10"],
    ]],
    ["Jury", "/admin-judges, /juryplan", "10 covers the live part", [
      ["must", "Assign and release judges to seats with search, load and reasons why someone is blocked. 10 only handles missing and reserve", "Today's view, or a picker in 10"],
      ["must", "Print the jury plan (A4 landscape per day) and publish or withdraw it", "Today's view"],
      ["should", "Seat table for all Durchgänge of the day. 10 shows the same two juries all day", "Popup in 10"],
      ["should", "Warnings for 15-year-olds, over the maximum load and free seats in later Durchgänge", "10"],
      ["keep", "Obligation per club and its fee, who can judge what, split and merge Durchgänge, judge list", "Planning before the event"],
    ]],
    ["Check-in", "/admin-check-in", "14, screen of the check-in device", [
      ["should", "Birth date and age, substitutes marked, moving through several matches with the arrow keys", "Check-in screen"],
      ["should", "What the club fee is made of, and what was paid", "Check-in screen, as a popup"],
    ]],
    ["Info board and displays", "/info-board, /admin-displays", "14", [
      ["must", "Photos after each act and in breaks, sponsor logos, event logo, QR code to the photos", "Info board; the mockup shows text only"],
      ["should", "Countdown for warm-ups and breaks", "Info board"],
      ["should", "Who paired a display when, valid until, expired ones", "14 has it in the log only"],
      ["should", "Pairing code runs out after 24 hours", "14"],
    ]],
    ["Public start list", "/startlist", "7, view Öffentlich", [
      ["should", "Start numbers, and shared warm-ups named", "7"],
      ["should", "Event logo, dates and place, and the “times are preliminary” note", "7"],
    ]],
    ["Acts overview", "/admin-acts-overview", "not in the mockups", [
      ["should", "Shuffle the start order of a category", "Editor of 1 and 1v"],
      ["keep", "Listen to and check songs, download originals, video applications, club completeness", "Work before the event"],
    ]],
    ["Categories and finals", "/admin-categories", "not in the mockups", [
      ["must", "Put the acts into the final's slots and publish the placement. In the mockups finalists stay open", "Today's view, with a link from the final in 1"],
      ["keep", "Heats and age limits", "Work before the event"],
    ]],
    ["Users", "/admin", "13", [
      ["should", "Give fixed roles by hand. 13 shows them but can't change them", "13, or today's user table"],
      ["should", "Protection of the Systemadmin and support roles, and the treasurer and music check roles", "13: the mockups know only six roles"],
    ]],
  ];
  const n = (l) => GAPS.flatMap((g) => g[3]).filter((x) => x[0] === l).length;
  C.vergleich = {
    name: "Compared with today",
    view: () => html`<div class="head"><h1>What today's views have and the mockups don't</h1></div><div class="page ov"><p class="lead">From reading the code of today's views, not from using them. ${n("must")} points are needed to run an event, ${n("should")} would be missed, and ${n("keep")} groups can stay in today's views.</p>
      ${GAPS.map(([name, path, now, list]) => html`<section class="panel cmp"><h2>${name}</h2><p class="small muted">Today: <code>${path}</code>. Mockup: ${now}</p>${list.map(([l, what, where]) => html`<div class="cr"><span><span class="chip ${L[l][1]}">${L[l][0]}</span></span><p>${what}</p><p class="small muted">${where}</p></div>`)}</section>`)}
      <p class="small muted">Not compared: medals, riders, payments, mails, backups and the club portal. They have nothing to do with the timeplan.</p></div>`,
  };
}
