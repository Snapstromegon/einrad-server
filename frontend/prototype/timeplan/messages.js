// Messages between teams, the jury seats and the parts both live screens share. In memory only.
const TEAMS = { orga: ["Veranstalter", "grid"], checkin: ["Check-in", "check"], jury: ["Juryleitung", "gavel"], musik: ["Musik", "music"], medien: ["Medien", "foto"], mod: ["Moderation", "mic"] };
/** A role, or a position that gives no role (Grillwagen, Einlass) and speaks for itself. */
const teamOf = (k) => TEAMS[k] ?? [rowOf(k)?.name ?? "Gelöschte Position", "tag"];
const teams = () => [...Object.keys(TEAMS), ...S.plan.strands.filter((s) => s.kind === "shift" && !s.roles?.length).map((s) => s.id)];
const PRIO = { now: "Sofort", soon: "Bald", any: "Zum Überbrücken" };
// list: {id, from, to: [roles], text, prio, until, info, at, done: [{r, t}], back, edited, key}
// plan: what moderation wants to say in the next block: {id, m, done}
// ready, mod: {act id: when its jury or moderation said it is ready for this act}
const M = { list: [], plan: [], seats: {}, ready: {}, mod: {}, n: 0 };
const resetPeople = () => {
  M.n = 0; M.list = []; M.ready = {}; M.mod = {};
  const add = (from, to, text, prio, x = {}) => { M.list.push({ id: ++M.n, from, to, text, prio, at: 700, done: [], ...x }); return M.n; };
  const car = add("orga", ["mod"], "Der Fahrer des blauen Kombis vor der Feuerwehrzufahrt wird gebeten, sofort umzuparken.", "now", { at: 706 });
  const grill = add("grill", ["mod", "checkin"], "Der Grill schließt um 14:00 Uhr. Wer noch eine Bratwurst möchte, sollte bald vorbeikommen.", "soon", { until: 840, at: 698 });
  add("waffel", ["mod"], "In der Cafeteria gibt es frische Waffeln und Kaffee.", "any", { at: 655 });
  add("medien", ["mod"], "Alle Fotos des Tages gibt es ab morgen Abend auf der Webseite.", "any", { at: 560, done: [{ r: "mod", t: 642 }] });
  const thanks = add("orga", ["mod"], "Ein großes Dankeschön an alle Helferinnen und Helfer an der Fahrfläche.", "any", { at: 570 });
  add("orga", ["mod"], "Bitte die Halle nur mit sauberen Hallenschuhen betreten.", "any", { at: 550, done: [{ r: "mod", t: 575 }] });
  add("mod", ["jury", "musik"], "Nach U13 machen wir eine kurze Durchsage, bitte erst danach starten.", "soon", { at: 704, info: true, until: 760 });
  add("jury", ["orga", "checkin"], "Jury 2 braucht nach U15 frisches Wasser am Tisch.", "soon", { at: 695, info: true, done: [{ r: "checkin", t: 699 }] });
  add("orga", ["jury", "mod", "musik", "medien"], "Das Finale beginnt fest um 15:40 Uhr, der Livestream wartet nicht.", "any", { at: 640, info: true });
  M.plan = [{ id: 1, m: thanks, done: 703 }, { id: 2, m: car, done: null }, { id: 3, m: grill, done: null }];
  const seat = (names) => names.map((n, i) => ({ k: i < 5 ? `T${i + 1}` : i < 10 ? `P${i - 4}` : `A${i - 9}`, n }));
  M.seats = {
    1: { seats: seat(["Sofia Lang", "Tim Krause", "Eva Vogel", "Lars Keller", "Nora Jung", "Uwe Hahn", "Ines Roth", "Kai Beck", "Lisa Franke", "Olaf Simon", "Jana Böhm", "Rolf Horn", "Vera Sauer"]), reserve: [{ k: "Ersatz T1", n: "Heike Busch", t: "T" }, { k: "Ersatz P1", n: "Dirk Kuhn", t: "P" }] },
    2: { seats: seat(["Karin Schulz", "Jörg Weber", "Petra Wolf", "Sven Klein", "Ute Koch", "Bernd Bauer", "Anja Müller", "Gabi Richter", "Ralf Becker", "Silke Wagner", "Holger Meyer", "Birgit Neumann", "Frank Schwarz"]), reserve: [{ k: "Ersatz T1", n: "Tanja Voigt", t: "T" }, { k: "Ersatz A1", n: "Peter Lorenz", t: "A" }] },
  };
  Object.assign(M.seats[2].seats[11], { out: true });
  Object.assign(M.seats[2].seats[7], { rel: entry("EWU15").slots[2].id });
  Object.assign(M.seats[1].seats[3], { out: true });
};
const send = (m) => { M.list.push({ id: ++M.n, at: S.now, done: [], ...m }); return M.n; };

/** Gaps the data already knows about, ready to be called out: [{key, role, text, t, label}]. */
const gaps = () => {
  const out = [], soon = upcoming(40).filter((x) => x.s?.kind === "act" && x.t < S.now + 100);
  for (const { e, s, t } of soon) {
    const miss = s.people.filter((p) => !p.in);
    if (miss.length) out.push({ key: `in-${s.id}`, role: "checkin", t, label: `${miss.map((p) => p.n).join(", ")} fehlt am Check-in`, sub: `${s.club}, ${catOf(e, s).short}, startet ${clock(t)}`, text: `${miss.map((p) => p.n).join(" und ")} vom Verein ${s.club}, bitte dringend zum Check-in kommen.` });
    if (!s.song) out.push({ key: `song-${s.id}`, role: "musik", t, label: `Musik fehlt: ${s.title}`, sub: `${s.riders}, ${s.club}, startet ${clock(t)}`, text: `${s.riders}${e.disc === "g" ? "" : ` vom Verein ${s.club}`}, bitte mit der Musik zur Regie kommen.` });
  }
  for (const [j, { seats }] of Object.entries(M.seats)) for (const q of seats) if (q.out && !q.sub) {
    const next = strandOf(S.plan, "main").find((e) => ["run", "planned"].includes(S.T[e.id].status) && juriesOf(e).includes(+j));
    if (next) out.push({ key: `seat-${j}${q.k}`, role: "jury", t: Math.max(S.now, S.T[next.id].start), label: `Jury ${j}, Platz ${q.k} ist leer`, sub: `${q.n} fehlt, nächster Einsatz ${next.short}`, text: `${q.n}, bitte umgehend zum Jurytisch kommen.` });
  }
  return out.sort((a, b) => a.t - b.t);
};
const called = (key) => M.list.find((m) => m.key === key && !m.back);
const doneBy = (m, r) => m.done.findLast((d) => d.r === r);
/** Why a message needs nobody any more, or null. It stays visible, struck through. */
const over = (m) => (m.back ? "zurückgezogen" : m.key && !gaps().some((g) => g.key === m.key) ? "geklärt" : m.until && m.until < S.now ? "abgelaufen" : null);
const openFor = (m, me) => !over(m) && m.to.some((r) => me.includes(r) && !doneBy(m, r));
const planned = (m) => M.plan.find((p) => p.m === m.id && !p.done);
const tick = (m, role) => { const d = doneBy(m, role); d ? m.done.splice(m.done.indexOf(d), 1) : m.done.push({ r: role, t: S.now }); };
/** Which juries judge a block; the tables of a double jury are Jury 1 and Jury 2. */
const juriesOf = (e) => (e.members ? [1, 2] : e.jury ? [e.jury] : []);
const juryOf = (e, s) => (e.members ? (s?.table ?? 0) + 1 : e.jury);
/** The next act a jury judges. */
const nextOf = (j) => { for (const e of strandOf(S.plan, "main")) for (const s of e.slots) if (isStart(s) && S.T[s.id].status === "planned" && juryOf(e, s) === j) return { e, s }; };
/** act: on the floor for this jury, judge: still judging, ready, or idle. Ready counts for one act, so it ends by itself when that act starts. */
const juryState = (j) => {
  const n = nextOf(j), main = strandOf(S.plan, "main");
  if (main.some((e) => e.slots.some((s) => isStart(s) && S.T[s.id].status === "run" && juryOf(e, s) === j))) return "act";
  if (n && M.ready[n.s.id] != null) return "ready";
  return main.some((e) => e.slots.some((s) => isStart(s) && juryOf(e, s) === j && (S.T[s.id].status === "judge" || (e === n?.e && S.prog[s.id]?.e != null)))) ? "judge" : "idle";
};
const JURY = { act: ["Kür läuft", "play"], judge: ["wertet", "gavel"], ready: ["ist bereit", "check"], idle: ["noch nicht bereit", "clock"] };
const readSecs = (text) => Math.max(4, Math.round(text.length / 14));

const Live = {
  top(title, extra) {
    const end = S.T[strandOf(S.plan, "main").at(-1).id].end, plan = S.base[strandOf(S.plan, "main").at(-1).id]?.end, d = S.offset, br = strandOf(S.plan, "main").find((e) => S.T[e.id].status === "planned" && e.type === "break");
    return html`<header class="lv-top"><h1>${title}</h1>${extra}<div><small class="muted">Uhrzeit</small><span class="num">${clock(Math.floor(S.now))}<span class="lv-s">:${String(Math.floor((S.now % 1) * 60)).padStart(2, "0")}</span></span></div>
      <div><small class="muted">${Math.abs(d) < 1.5 ? "Im Plan" : d > 0 ? "Verzug" : "Voraus"}</small><span class="num ${delayCls(d)}">${mmss(Math.abs(d))}</span></div>
      <div><small class="muted">${br ? br.title : "Pause"}</small><span class="num lv-s">${br ? `in ${mins(S.T[br.id].start - S.now)}` : "keine mehr"}</span></div>
      <div><small class="muted">Ende ca.${plan ? html`<span class="pln"> (geplant ${clock(plan)})</span>` : ""}</small><span class="num lv-s">${clock(end)}</span></div></header>`;
  },
  /** For moderation and music: may the next act start? */
  signal() {
    const x = upcoming(1)[0];
    if (!x?.s || !isStart(x.s)) return nothing;
    const j = juryOf(x.e, x.s), st = juryState(j), run = current()?.key === "a", lack = [x.s.kind === "act" && !x.s.song ? "Musik fehlt" : 0, x.s.people?.some((p) => !p.in) ? "nicht eingecheckt" : 0].filter(Boolean);
    return html`<div class="sig ${st}" role="status">${ico(JURY[st][1])}<span class="grow"><b>Jury ${j} ${st === "act" ? "sieht die Kür" : JURY[st][0]}</b><small>${st !== "ready" ? `Als Nächstes „${x.s.title}“` : lack.length ? `„${x.s.title}“: ${lack.join(", ")}` : `„${x.s.title}“ kann ${run ? "nach der laufenden Kür " : ""}starten`}</small></span></div>`;
  },
  /** The jury lead's switch, per jury. */
  ready: (js) => js.map((j) => { const st = juryState(j), n = nextOf(j); return html`<div class="rdy ${st}"><span class="grow"><b>Jury ${j}</b><small>${st === "act" ? html`<b class="lk">${ico("lock")} Kür läuft</b>, dann` : n ? "Danach" : ""} ${n ? ` „${n.s.title}“, ${clock(S.T[n.s.id].start)}` : "Keine Kür mehr heute"}</small></span><div class="seg ${st === "act" ? "lockd" : ""}" role="group" aria-label="Stand von Jury ${j}"><button ?disabled=${!n || st === "act"} aria-pressed=${String(st === "judge" || st === "idle")} @click=${on(() => { delete M.ready[n.s.id]; })}>${st === "act" ? ico("lock") : nothing}${st === "idle" ? "Nicht bereit" : "Wertet"}</button><button class="yes" ?disabled=${!n || st === "act"} aria-pressed=${String(st === "ready")} @click=${on(() => { M.ready[n.s.id] = S.now; toast("Moderation und Musik sehen: bereit"); })}>${ico(st === "act" ? "lock" : "check")}Bereit</button></div></div>`; }),
  songChip: (e, s) => (s.kind !== "act" ? nothing : s.video ? html`<span class="chip">${ico("video")}Video ${mmss(s.song / 60)}</span>` : s.song ? html`<span class="chip ${s.song / 60 > catOf(e, s).act ? "warn" : ""}">${ico("music")}${mmss(s.song / 60)}${s.song / 60 > catOf(e, s).act ? ` von ${catOf(e, s).act}:00` : ""}</span>` : html`<span class="chip bad">${ico("music")}Musik fehlt</span>`),
  inChip: (s) => (s.people?.some((p) => !p.in) ? html`<span class="chip bad">${ico("warn")}nicht eingecheckt</span>` : nothing),
  /** Other starts of the same riders today. */
  again: (s) => (s.people && s.people.length < 3 ? s.people.flatMap((p) => strandOf(S.plan, "main").flatMap((e) => e.slots.filter((x) => x.id !== s.id && x.club === s.club && x.people?.some((q) => q.n === p.n)).map((x) => `${s.people.length > 1 ? `${p.n}: ` : ""}${S.T[x.id].status === "planned" ? "startet noch" : "ist schon gestartet"} in ${catOf(e, x).title}, ${clock(S.T[x.id].start)}`))) : []),
  /** The song of the running act; after a start by hand it follows the real player. */
  wave(s, limit) {
    const len = s.song / 60, at = begunAt(s), pos = at == null ? 0 : (MU.cue === s.id && s.id in MU.begun ? Music.pos() / s.song : Math.min(1, (S.now - at) / len));
    return html`<div class="wave" aria-hidden="true">${loud(s, 90).map((h, i) => html`<i class=${i / 90 < pos ? "pd" : ""} style="height:${h}%"></i>`)}${limit < len ? html`<u style="left:${(limit / len) * 100}%"></u>` : nothing}</div><small>Musik ${mmss(pos * len)} von ${mmss(len)}</small>`;
  },
  /** What is going on right now, in one line. */
  strip() {
    const q = Flow.status(), len = q.to != null && q.to - q.from, at = S.now - q.from, over = len && at > len + 0.02, down = ["warm", "break", "award"].includes(q.k);
    return html`<section class="panel sts ${q.k}" role="status"><span class="si">${ico(q.icon)}</span><div class="s1"><b>${q.title}</b></div><div class="grow s2"><b>${q.what}</b><small>${q.sub}</small></div>
      ${q.from != null && q.k !== "stuck" ? html`<div class="s3 num"><b>${over && down ? "+" : ""}${mmss(over && down ? at - len : down ? len - at : at)}</b><small>${over && down ? "länger als geplant" : down ? "noch" : len ? `von ${mmss(len)}` : "seit der Kür"}</small></div>` : nothing}
      ${len ? html`<div class="track ${over ? "over" : ""}"><i style="width:${Math.min(100, (at / len) * 100)}%"></i></div>` : nothing}</section>`;
  },
  /** A frame of the video, drawn: riders on a floor. It moves while the video plays. */
  video: (s) => { const on1 = MU.state === "play" && MU.cue === s.id, t = on1 ? Music.pos() : 0; return html`<div class="vid ${on1 ? "on" : ""}"><svg viewBox="0 0 160 90" role="img" aria-label="Video ${s.title}"><rect width="160" height="62" fill="#23405f"/><rect y="62" width="160" height="28" fill="#b98a55"/><path d="M0 14h160M0 30h160" stroke="#35587d" stroke-width="2"/><g transform="translate(${80 + Math.sin(t / 3) * 48} 0)" fill="none" stroke="#fff" stroke-width="2.500" stroke-linecap="round"><circle cy="66" r="9"/><path d="M0 66V50M-3 50h6M0 48V34M0 37l-13-7M0 37l13-7M0 48l5 9"/><circle cy="29" r="4" fill="#fff"/></g></svg>${on1 ? nothing : html`<span>${ico("play")}</span>`}<i style="width:${(t / s.song) * 100}%"></i></div>`; },
  /** What is on the floor now, with everything known about it. */
  current(extra) {
    const c = current();
    if (!c) return html`<section class="panel cur"><h2>${S.step ? "Noch nicht gestartet" : "Zeitplan beendet"}</h2>${S.step ? extra?.() ?? nothing : nothing}</section>`;
    const acts = c.e.slots.filter(isStart), s = c.s, cat = s ? catOf(c.e, s) : c.e, same = c.e.members && s ? acts.filter((x) => x.cat === s.cat) : acts, len = Math.max(0.1, c.to - c.from), at = S.now - c.from, over = at > len + 0.02, next = acts.find((x) => S.T[x.id].status === "planned");
    return html`<section class="panel cur" data-d=${cat.disc}><div class="ph"><span class="phc ${c.key}">${c.phase}</span><b>${cat.title}</b>${s && isStart(s) ? html`<span class="muted">Kür ${same.indexOf(s) + 1} von ${same.length}</span>` : c.key === "w" ? html`<span class="muted">${c.cats ? `nur ${c.cats.map((x) => c.e.members.find((m) => m.id === x).short).join(", ")}` : `${acts.length} Küren`}</span>` : nothing}${c.e.members ? html`<span class="chip">Doppeljury${s ? `, Tisch ${s.table + 1}` : ""}</span>` : nothing}</div>
      ${c.key === "j" ? html`<p class="muted" style="margin-top:8px">Das war</p>` : nothing}<h2>${s?.title ?? (c.key === "w" ? "Einfahren" : c.phase)}</h2>
      ${s?.people ? html`<div class="ppl">${s.people.map((p) => html`<span>${p.n}</span>`)}</div><p class="desc"><b>${s.club}</b></p>${s.desc ? html`<p class="desc">${s.desc}</p>` : nothing}` : s ? html`<p class="desc">${s.riders}</p>` : next ? html`<p class="desc">Zuerst startet „${next.title}“, ${next.riders}</p>` : c.e.say ? html`<p class="desc">${c.e.say}</p>` : nothing}
      ${s ? html`<div class="facts">${Live.songChip(c.e, s)}${Live.inChip(s)}${Live.again(s).map((x) => html`<span class="chip" style="white-space:normal">${ico("info")}${x}</span>`)}</div>` : nothing}
      <div class="pg ${over ? "over" : ""}"><span class="num">${["w", "b"].includes(c.key) ? (over ? html`+${mmss(at - len)} <small>länger als geplant</small>` : html`<small>noch</small> ${mmss(len - at)}`) : c.wait ? html`<small>wartet auf Musik</small>` : html`${mmss(at)}`} <small>/ ${mmss(len)}</small></span><div class="track"><i style="width:${Math.min(100, (at / len) * 100)}%"></i></div></div>
      ${c.key === "a" && s.song && !s.video ? Live.wave(s, cat.act) : nothing}${extra?.(c) ?? nothing}</section>`;
  },
  /** Upcoming starts under their category, with whatever each screen adds. */
  next(n, tags) {
    const list = upcoming(n); let head = null;
    return html`<section class="panel scr nx"><h2>Als Nächstes</h2><ol class="nxt">${list.map((x, i) => {
      const cat = x.s ? catOf(x.e, x.s).title : null, h = cat && !x.e.members && cat !== head; head = cat;
      return html`${h ? html`<li class="hd"><span class="code" data-d=${x.e.disc}>${x.e.short}</span>${cat}</li>` : nothing}<li class="${x.s ? "" : "ent"} ${i ? "" : "first"}"><time class="num">${clock(x.t)}</time>${x.e.members ? html`<span class="code" data-d=${catOf(x.e, x.s).disc}>${catOf(x.e, x.s).short}</span>` : nothing}<span class="grow"><b>${x.s?.title ?? x.e.title}</b><small>${x.s ? `${x.s.riders}${x.s.club && x.e.disc !== "g" ? ` · ${x.s.club}` : ""}${x.e.members ? ` · ${cat}` : ""}` : `${mins(x.e.dur)}${x.e.internal ? ", nur intern" : ""}`}</small>${i === 0 && x.s?.desc ? html`<small>${x.s.desc}</small>` : nothing}</span>${x.s ? html`<span class="tags">${tags?.(x) ?? nothing}${Live.inChip(x.s)}${Live.songChip(x.e, x.s)}</span>` : nothing}</li>`;
    })}</ol></section>`;
  },
  plan: () => html`${strandOf(S.plan, "main").filter((e) => S.T[e.id].status !== "done" && !isEmpty(e) && S.T[e.id].end - S.T[e.id].start > 0.5).map((e) => { const b = S.base[e.id], t = S.T[e.id]; return html`<div class="ol" data-d=${discOf(e)}><time class="num">${clock(t.start)}</time><span class="grow"><b>${e.title}</b>${e.say ? html`<small style="display:block">${e.say}</small>` : nothing}<span class="bar">${phases(e)}</span></span>${b && Math.abs(b.start - t.start) >= 2 ? html`<s class="num small muted">${clock(b.start)}</s>` : nothing}${e.final ? ico("star") : e.type === "award" ? ico("trophy") : nothing}${e.fixed != null ? ico("lock") : nothing}</div>`; })}`,
  dlg: (title, body) => html`<div class="dlg" @click=${on((ev) => { if (ev.target === ev.currentTarget) U.dlg = null; })}><section role="dialog" aria-modal="true" aria-label=${title}><header class="row"><h2 class="grow">${title}</h2><button class="btn small flat" aria-label="Schließen" @click=${on(() => (U.dlg = null))}>${ico("x")}</button></header><div class="dlg-b">${body}</div></section></div>`,
};

const chips = (keys, on1, pick, label) => html`<div class="who-row" role="group" aria-label=${label}><small>${label}</small>${keys.map((r) => html`<button type="button" aria-pressed=${String(on1(r))} @click=${on(() => pick(r))}>${ico(teamOf(r)[1])}${teamOf(r)[0]}</button>`)}</div>`;
/** Write or change a message: from one of my roles to any set of roles. `W` is the draft of one screen. */
const composer = (W, me, templates = []) => {
  if (!me.includes(W.from)) W.from = me[0];
  W.to ??= [me.includes("mod") ? "jury" : "mod"]; W.prio ??= "soon"; W.text ??= "";
  const all = teams(), clear = () => Object.assign(W, { id: null, text: "", until: undefined, info: false, open: false });
  const submit = () => {
    if (!W.text.trim()) return toast("Bitte erst einen Text eingeben");
    if (!W.to.length) return toast("Bitte mindestens einen Empfänger wählen");
    const m = { from: W.from, to: [...W.to], text: W.text.trim(), prio: W.prio, until: W.until, info: W.info, ...(W.by ? { by: W.by } : {}) };
    const old = W.id && M.list.find((x) => x.id === W.id);
    if (old) Object.assign(old, m, { edited: S.now, done: old.done.filter((d) => m.to.includes(d.r)) }); else send(m);
    toast(old ? "Meldung geändert" : `Gesendet an ${W.to.map((r) => teamOf(r)[0]).join(", ")}`); clear();
  };
  return html`<form class="comp ${W.open ? "open" : ""}" @submit=${on((ev) => { ev.preventDefault(); submit(); })}>
    ${W.open ? html`${W.id ? html`<div class="row"><b class="grow">Meldung ändern</b></div>` : nothing}${chips(me, (r) => W.from === r, (r) => (W.from = r), "Als")}
      ${chips(all, (r) => W.to.includes(r), (r) => (W.to = W.to.includes(r) ? W.to.filter((x) => x !== r) : [...W.to, r]), "An")}
      <button type="button" class="lnk" @click=${on(() => (W.to = W.to.length === all.length ? [] : all))}>${W.to.length === all.length ? "Keine" : "Alle auswählen"}</button>
      ${templates.length ? html`<div class="tpl">${templates.map(([n, t, x]) => html`<button type="button" class="btn small" @click=${on(() => Object.assign(W, { text: t, ...x }))}>${n}</button>`)}</div>` : nothing}` : nothing}
    <div class="row in1"><textarea rows=${W.open ? 3 : 1} aria-label="Text der Meldung" placeholder="Neue Meldung schreiben" .value=${W.text} @focus=${on(() => (W.open = true))} @input=${on((ev) => (W.text = ev.target.value))} @keydown=${on((ev) => { if (ev.key === "Enter" && !ev.shiftKey) { ev.preventDefault(); submit(); ev.target.blur(); } if (ev.key === "Escape") { clear(); ev.target.blur(); } })}></textarea>${W.open ? nothing : html`<button type="button" class="btn small" aria-label="Meldung schreiben" @click=${on(() => (W.open = true))}>${ico("plus")}</button>`}</div>
    ${W.open ? html`<div class="row wrap">${seg(Object.entries(PRIO), W.prio, (v) => (W.prio = v))}<label class="row small"><input type="checkbox" .checked=${!!W.info} @change=${on(() => (W.info = !W.info))}>Nicht durchsagen</label><label class="row small">bis <input type="time" aria-label="Gilt bis" .value=${W.until ? clock(W.until) : ""} @change=${on((ev) => (W.until = ev.target.value ? parseTime(ev.target.value) : undefined))}></label></div>
      <div class="row"><button class="btn go">${W.id ? "Speichern" : "Senden"}</button><button type="button" class="btn flat" @click=${on(clear)}>Abbrechen</button></div>` : nothing}</form>`;
};
/** Everything my roles sent or received, newest first. Settled ones stay, struck through. */
const stream = (W, me, templates) => {
  W.show ??= "mine";
  // Where the plan is on the same screen, planned items show only there.
  const mine = M.list.filter((m) => !(W.hasPlan && planned(m)) && (me.includes(m.from) || m.to.some((r) => me.includes(r))));
  const list = mine.filter((m) => W.show === "all" || (W.show === "out" ? me.includes(m.from) : openFor(m, me))).sort((a, b) => b.at - a.at || b.id - a.id);
  return html`<div class="row wrap st-h"><h2 class="grow">Meldungen</h2>${seg([["mine", `An mich offen ${mine.filter((m) => openFor(m, me)).length}`], ["out", "Von mir"], ["all", "Alle"]], W.show, (v) => (W.show = v))}</div>
    <div class="stream">${list.map((m) => {
      const out = me.includes(m.from), why = over(m), forMe = m.to.filter((r) => me.includes(r)), gone = why || (forMe.length ? forMe.every((r) => doneBy(m, r)) : m.to.every((r) => doneBy(m, r)));
      return html`<article class="ms ${m.prio} ${out ? "out" : ""} ${gone ? "gone" : ""} ${W.id === m.id ? "sel" : ""}"><div class="mt"><b>${ico(teamOf(m.from)[1])} ${teamOf(m.from)[0]}</b>${m.by ? html`<span>(${m.by})</span>` : nothing}<span>→</span>${m.to.map((r) => { const d = doneBy(m, r); return html`<span class=${d ? "ok" : ""}>${teamOf(r)[0]}${d ? ` ✓ ${clock(d.t)}` : r === "mod" && planned(m) ? " (eingeplant)" : ""}</span>`; })}<time class="num">${clock(m.at)}</time></div>
        <p>${m.text}</p>
        <div class="ma">${why ? html`<span class="chip">${why}</span>` : m.prio === "now" ? html`<span class="chip bad">Sofort</span>` : nothing}${!why && m.until ? html`<span class="chip">bis ${clock(m.until)}</span>` : nothing}${m.info ? html`<span class="chip">Info</span>` : nothing}${m.edited ? html`<small>geändert ${clock(m.edited)}</small>` : nothing}<span class="grow"></span>
          ${why ? nothing : forMe.map((r) => (r === "mod" && !m.info ? (planned(m) ? nothing : html`<button @click=${on(() => { M.plan.push({ id: ++M.n, m: m.id, done: null }); toast("Für den nächsten Block eingeplant"); })}>${ico("plus")}${doneBy(m, "mod") ? "Noch einmal" : "Einplanen"}</button>`) : html`<button @click=${on(() => tick(m, r))}>${doneBy(m, r) ? html`${ico("undo")}Wieder offen` : html`${ico("check")}${forMe.length > 1 ? `${teamOf(r)[0]}: ` : ""}Erledigt`}</button>`))}
          ${out && !why ? html`<button aria-label="Meldung ändern" @click=${on(() => Object.assign(W, { id: m.id, from: m.from, to: [...m.to], text: m.text, prio: m.prio, until: m.until, info: m.info, open: true }))}>Ändern</button><button @click=${on(() => { m.back = true; toast("Zurückgezogen"); })}>Zurückziehen</button>` : nothing}</div></article>`;
    })}${list.length ? nothing : html`<p class="muted" style="padding:14px 2px">${W.show === "mine" ? "Für dich ist nichts offen." : "Noch keine Meldungen."}</p>`}</div>${composer(W, me, templates)}`;
};

/** Ready-made texts per role or position. */
const TPL = {
  waffel: () => [["Frisch da", "Am Waffelwagen gibt es frische Waffeln und Kaffee.", { prio: "any" }], ["Ausverkauft", "Die Waffeln sind leider ausverkauft.", { prio: "soon" }]],
  grill: () => { const e = Math.ceil((S.now + 30) / 15) * 15; return [["Schließt bald", `Der Grill schließt um ${clock(e)} Uhr. Wer noch etwas möchte, sollte bald vorbeikommen.`, { prio: "soon", until: e }], ["Ausverkauft", "Die Bratwürste sind leider ausverkauft, Waffeln gibt es weiterhin.", { prio: "soon" }]]; },
  orga: () => [["Auto umparken", "Der Fahrer des Wagens mit dem Kennzeichen … wird gebeten, sofort umzuparken.", { prio: "now" }], ["Fundsache", "Am Infotisch wurde … abgegeben.", { prio: "any" }], ["Vereinsleitung", "Die Vereinsvertretungen kommen bitte kurz zum Infotisch.", { prio: "soon" }]],
  checkin: () => [["Check-in schließt", "Der Check-in schließt in 15 Minuten. Bitte jetzt alle anmelden.", { prio: "soon" }]],
  musik: () => [["Finalmusik", "Bitte die Musik fürs Finale bis 13:00 Uhr in der Regie abgeben.", { prio: "soon", until: 780 }]],
  medien: () => [["Gruppenfoto", "Alle Gruppen kommen bitte direkt nach ihrer Kür zum Gruppenfoto an den Ausgang.", { prio: "soon" }], ["Kein Blitz", "Bitte ohne Blitz fotografieren, er blendet beim Fahren.", { prio: "any" }]],
  jury: () => [["Alle zum Tisch", "Alle Jurymitglieder des nächsten Durchgangs bitte zum Jurytisch.", { prio: "soon" }]],
};
/** The missing rider, song or judge turned up. */
const solveGap = (x) => { const id = x.key.slice(x.key.indexOf("-") + 1); if (x.role === "checkin") { { const s = slotOf(id)[1]; Desk.set(s.club, s.people.map((p) => p.n), true); } toast("Eingecheckt, die Meldung ist geklärt"); } else if (x.role === "musik") { slotOf(id)[1].song = 172; toast("Musik ist da, die Meldung ist geklärt"); } else { const q = M.seats[id[0]].seats.find((s) => s.k === id.slice(1)); q.out = false; toast(`${q.n} ist da`); } };
