// The player, running the plan by hand and what is awarded. In memory only, nothing sounds. Song positions are seconds.
const MU = {};
const resetMusic = () => Object.assign(MU, {
  net: true, player: "here", state: "stop", cue: null, from: 0, at: 0, volume: 0.8, error: "",
  begun: {}, // {act id: when its music started}, null while a started act waits for it
  marks: {}, // {act id: second where its highlight for the award ceremony starts}
  ended: null, // {id, t}: the running act whose music played to its end, and when
  autoAt: 0, // real time of the last automatic step, so a late click does not start the next act
  called: {}, // {award place id: when it was called up}
  original: new Set(), hidden: new Set(),
});
/** An act on any day. Looked up by id, because undo replaces the objects. */
const actById = (id) => { for (const d of S.days) for (const e of d.plan.entries) { const s = e.slots.find((x) => x.id === id); if (s) return s; } };
/** What the file check knows about a song or video: made up, but stable per act. */
const songInfo = (s) => { const n = parseInt(s.id.slice(1)) || 0; return { file: `${s.title.toLowerCase().replaceAll(" ", "-")}.${s.video ? "mp4" : "mp3"}`, checked: n % 5 !== 0, quiet: !s.video && n % 7 === 3 }; };
/** Loudness values; the first seconds are silent for some songs. */
const loud = (s, n = 120) => { const q = (parseInt(s.id.slice(1)) || 0) + 3; return Array.from({ length: n }, (_, i) => (q % 3 === 0 && i < 4 ? 3 : 18 + Math.abs(Math.sin(i * 0.41 * q) * Math.cos(i * 0.13 + q)) * 82)); };
/** Where the award music starts: the marked spot, otherwise the loudest part. */
const markOf = (s) => MU.marks[s.id] ?? Math.max(0, Math.round((loud(s).indexOf(Math.max(...loud(s))) / 120) * s.song) - 2);
/** Players are paired devices plus this browser and the server's sound card. */
const players = () => [{ id: "here", name: "Hier im Browser", kind: "", ok: true, audio: true }, { id: "server", name: "Soundkarte am Server", kind: "Server", ok: MU.net, audio: true },
  ...S.plan.devices.filter((d) => d.pos === "player" && !d.locked).map((d) => ({ id: d.id, name: d.name, kind: d.screen ? "Leinwand mit Ton" : "Web-Player", screen: d.screen, ok: MU.net && d.seen == null, audio: !!d.audio, seen: d.seen }))];
/** Videos need a picture, so they always go to the screen, with their sound. */
const playerNow = () => { const all = players(); return (MU.cue && actById(MU.cue)?.video && all.find((p) => p.screen)) || (all.find((p) => p.id === MU.player) ?? all[0]); };
/** When the clock of an act began: with its music when started by hand, null while it still waits. */
const begunAt = (s) => (s.id in MU.begun ? MU.begun[s.id] : S.T[s.id].start);

const AUTO_SECS = 5;
const Music = {
  cue: () => (MU.cue ? actById(MU.cue) : null),
  pos: () => (MU.state === "play" ? Math.min(Music.cue().song, MU.from + (S.live - MU.at) * 60) : 0),
  /** Keeps the song of the running or next act loaded. One that still plays is left alone. */
  sync() {
    if (MU.state === "play" && Music.pos() >= Music.cue().song) {
      const c = current();
      MU.state = "stop";
      if (c?.key === "a" && c.s.id === MU.cue) MU.ended = { id: MU.cue, t: MU.at + (Music.cue().song - MU.from) / 60 };
    }
    if (MU.state === "play") return;
    const c = current(), x = upcoming(1)[0], s = c?.e.type === "award" ? Award.now(c.e)?.s : c?.key === "a" ? c.s : x?.s;
    const id = s?.song ? s.id : null;
    if (MU.cue !== id) Object.assign(MU, { cue: id, error: "" });
  },
  /** Seconds until the act ends by itself, or null. Only after its music played to the end, not after "Stopp". */
  left() { const c = current(); return MU.ended && c?.key === "a" && c.s.id === MU.ended.id ? Math.max(0, AUTO_SECS - (S.live - MU.ended.t) * 60) : null; },
  /** Runs with the clock on every screen. */
  tick() { Music.sync(); if (Music.left() === 0) { MU.autoAt = Date.now(); Flow.forward(); } },
  /** Plays a song from a second on; false when the player can't. */
  play(s, from = 0) {
    MU.cue = s.id; MU.state = "stop"; MU.ended = null;
    const p = playerNow();
    MU.error = !p.ok ? `Keine Verbindung zu „${p.name}“.` : !p.audio ? `Auf „${p.name}“ muss noch jemand „Audio aktivieren“ antippen.` : "";
    if (MU.error) return false;
    Object.assign(MU, { state: "play", from, at: S.live });
    return true;
  },
  stop() { MU.state = "stop"; },
  /** Plays the running act (its clock starts again) or the called award place from the start. */
  again() {
    const c = current();
    if (c?.e.type === "award") { const n = Award.now(c.e); if (n?.s) Music.play(n.s, markOf(n.s)); } else if (c?.key === "a" && Music.play(c.s)) MU.begun[c.s.id] = S.live;
  },
  choose(id) { Music.stop(); MU.player = id; MU.error = ""; },
};

/** Planned awards of a ceremony. entry.awards = [{id, cat, title, places: [{id, p, music, act}]}], called in the plan's awardOrder. */
const Award = {
  sort: (ps) => { const o = S.plan.awardOrder; return [...ps].sort((x, y) => o.indexOf(x.p) - o.indexOf(y.p)); },
  /** All ceremonies of the event: [{day, e, t, past}]. */
  all: () => S.days.flatMap((d, day) => { const T = day === S.day ? S.T : timesOf(day); return strandOf(d.plan, "main").filter((e) => e.type === "award").map((e) => ({ day, e, t: T[e.id].start, past: day < LIVE || d.prog[e.id]?.e != null })); }),
  places: (e) => (e.awards ?? []).flatMap((a) => Award.sort(a.places).map((p) => ({ a, p, s: p.act ? actById(p.act) : null }))),
  now: (e) => Award.places(e).filter((x) => MU.called[x.p.id] != null).sort((x, y) => MU.called[y.p.id] - MU.called[x.p.id])[0],
  next: (e) => Award.places(e).find((x) => MU.called[x.p.id] == null),
};

const whoOf = (s) => (s.kind === "finalist" ? s.title : s.people?.length > 3 ? s.club : s.riders);
const Flow = {
  /** What "Weiter" does next: {verb, what, note, go}, or null at the end of the day. */
  next() {
    const st = S.step, c = current();
    if (!st) return null;
    const { entry: e, slot: s } = st, run = () => { Music.stop(); doStep(S.plan, S.prog, st, S.live); };
    if (st.do === "skip") return { verb: "Überspringen", what: e.short, go: run };
    if (st.do === "startEntry") return { verb: e.kind === "block" ? "Einfahren starten" : "Starten", what: e.members ? e.members.map((m) => m.short).join(", ") : e.title, note: e.type === "award" ? `${Award.places(e).length} Plätze geplant` : mins(e.kind === "block" ? e.warm : e.dur), go: run };
    if (st.do === "endEntry") {
      const n = c?.e === e && e.type === "award" && Award.next(e);
      if (n) return { verb: `${n.p.p}. Platz`, what: n.a.title, note: !n.p.act ? "Noch niemand zugeordnet" : `${whoOf(n.s)}${!n.p.music ? ", ohne Musik" : n.s.song ? `, „${n.s.title}“ ab ${mmss(markOf(n.s) / 60)}` : ", Musik fehlt"}`, go() { Music.stop(); MU.called[n.p.id] = S.live + Object.keys(MU.called).length / 1e6; if (n.p.music && n.s?.song) Music.play(n.s, markOf(n.s)); } };
      return { verb: "Beenden", what: e.title, go: run };
    }
    if (st.do === "endSlot") return s.kind === "break" ? { verb: "Beenden", what: s.title, go: run } : { verb: `${s.video ? "Video" : "Kür"} beenden`, what: whoOf(s), note: "Danach wertet die Jury", go: run };
    if (s.kind === "break") return { verb: "Starten", what: s.title, note: `${s.dur} min`, go: run };
    return { verb: `${s.video ? "Video" : "Kür"} starten`, what: whoOf(s), start: true, note: s.video ? "Läuft auf der Leinwand" : s.song ? "Musik startet mit" : s.kind === "act" ? "Ohne Musik, sie fehlt" : "", go() { run(); if (s.song) MU.begun[s.id] = Music.play(s) ? S.live : null; } };
  },
  forward() {
    const n = Flow.next();
    if (!n) return;
    // The next entry starts although the last act is still being judged.
    for (const e of strandOf(S.plan, "main")) if (S.prog[e.id]?.e > S.live && e !== S.step.entry) S.prog[e.id].e = S.live;
    const skip = S.step.do === "skip";
    MU.ended = null;
    n.go(); recompute(); Music.sync();
    if (skip) Flow.forward();
  },
  /** The last thing that happened in the main hall, as {label, undo}, or null. */
  back() {
    const P = S.prog, e = strandOf(S.plan, "main").findLast((x) => P[x.id]?.s != null && !isEmpty(x));
    if (!e) return null;
    const s = e.slots.findLast((x) => P[x.id]?.s != null), drop = (id, k) => { delete P[id][k]; }, place = e.type === "award" && P[e.id].e == null && Award.now(e);
    if (place) return { label: `Aufruf zurücknehmen: ${place.p.p}. Platz, ${place.a.title}`, undo: () => { Music.stop(); delete MU.called[place.p.id]; } };
    if (!s) return P[e.id].e != null ? { label: `„${e.title}“ läuft wieder`, undo: () => drop(e.id, "e") } : { label: `Start von „${e.title}“ zurücknehmen`, undo: () => { delete P[e.id]; } };
    if (P[s.id].e != null) return { label: `„${s.title}“ läuft wieder`, undo: () => { drop(s.id, "e"); drop(e.id, "e"); } };
    return { label: `Start von „${s.title}“ zurücknehmen`, undo: () => { delete P[s.id]; delete MU.begun[s.id]; Music.stop(); if (s === e.slots[0] && !S.T[e.id].warm) delete P[e.id]; } };
  },
  /** What is going on, in one word: {k, icon, title, what, sub, from, to}. */
  status() {
    const c = current(), x = upcoming(1)[0], next = x?.s && isStart(x.s) ? `Gleich: ${whoOf(x.s)}, „${x.s.title}“` : x ? `Gleich: ${x.e.title}` : "";
    if (!c) return S.step ? { k: "wait", icon: "clock", title: "Warten", what: S.live < 560 ? "Noch nicht gestartet" : "Weiter geht es mit dem Knopf", sub: next } : { k: "end", icon: "check", title: "Fertig", what: "Programm beendet", sub: "" };
    const { e, s } = c, t = { from: c.from, to: c.to }, cat = s && isStart(s) ? catOf(e, s) : e, acts = e.slots.filter(isStart), same = e.members && s ? acts.filter((q) => q.cat === s.cat) : acts;
    if (c.key === "w") return S.now >= c.to ? { k: "wait", icon: "clock", title: "Warten", what: "Einfahrzeit ist vorbei", sub: next, ...t } : { k: "warm", icon: "warm", title: "Einfahren", what: cat.title, sub: next, ...t };
    if (c.key === "a") return { k: c.wait ? "stuck" : "act", icon: s.video ? "video" : "play", title: c.wait ? "Musik startet nicht" : s.video ? "Video läuft" : "Kür läuft", what: `${whoOf(s)}, „${s.title}“`, sub: `${cat.title}, Kür ${same.indexOf(s) + 1} von ${same.length}`, ...t };
    if (c.key === "j") { const n = nextOf(juryOf(e, s)); return n && M.ready[n.s.id] != null ? { k: "wait", icon: "clock", title: "Warten", what: "Jury ist fertig", sub: next, ...t, to: null } : { k: "jury", icon: "gavel", title: "Jury wertet", what: `${whoOf(s)}, „${s.title}“`, sub: next, ...t }; }
    if (e.type === "award") { const n = Award.now(e), all = Award.places(e); return { k: "award", icon: "trophy", title: "Siegerehrung", what: n ? `${n.p.p}. Platz, ${n.a.title}` : "Noch kein Platz aufgerufen", sub: `${n?.s ? `${whoOf(n.s)}, ` : ""}${all.filter((q) => MU.called[q.p.id] != null).length} von ${all.length} aufgerufen`, ...t }; }
    return { k: "break", icon: s || ["break", "buffer"].includes(e.type) ? "pause" : "star", title: s || e.type === "break" ? "Pause" : e.type === "buffer" ? "Puffer" : e.internal ? "Intern" : "Programm", what: s?.title ?? e.title, sub: next, ...t };
  },
  /** Is a start ready? [key, icon, name, state, text] with state ok, warn, bad, wait (not yet) or na. `live` asks the jury and moderation, otherwise only the seats count. */
  checks(e, s, live) {
    const j = juryOf(e, s), gone = M.seats[j]?.seats.filter((q) => q.out && !q.sub).map((q) => q.k) ?? [], act = s.kind === "act", miss = s.people?.filter((p) => !p.in).length ?? 0, st = juryState(j);
    return [
      ["jury", "gavel", "Jury", live && st === "ready" ? "ok" : gone.length ? "bad" : live ? "wait" : "ok", live && st === "ready" ? "bereit" : gone.length ? `${gone.join(", ")} leer` : live ? (st === "idle" ? "offen" : "wertet noch") : "vollständig"],
      ["song", s.video ? "video" : "music", s.video ? "Video da" : "Musik da", !act ? "wait" : s.song ? "ok" : "bad", !act ? "Finalist offen" : s.song ? mmss(s.song / 60) : "fehlt"],
      ["check", "ear", "Geprüft", !act || !s.song ? "wait" : songInfo(s).checked ? "ok" : "warn", !act || !s.song ? "noch nicht" : songInfo(s).checked ? "geprüft" : "ungeprüft"],
      ...(live ? [["mod", "mic", "Moderation", M.mod[s.id] != null ? "ok" : "wait", M.mod[s.id] != null ? "bereit" : "offen"]] : []),
      ["in", "user", "Check-in", s.video ? "na" : !act ? "wait" : miss ? "bad" : "ok", s.video ? "nicht nötig" : !act ? "Finalist offen" : miss ? `${miss} ${miss === 1 ? "fehlt" : "fehlen"}` : "alle da"],
    ];
  },
};
