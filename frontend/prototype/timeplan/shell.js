// PROTOTYPE shell: hash routing, simulated clock, prototype bar, editor sheet.
const { html, svg, render, nothing } = Lit;
const U = { sel: null, playing: true, speed: 1, manual: false, about: false, toast: null };
const C = {}; // concept key -> {n, name, q, f: [[id, text]], view(), after?()}

const ICONS = {
  ear: "M7 9a5 5 0 0 1 10 0c0 4-4 4.500-4 8a3 3 0 0 1-5.500 1.500M10 9.500a2 2 0 0 1 4 0c0 1.500-1.500 2-1.500 3", dots: "M6 12h.01M12 12h.01M18 12h.01", warm: "M5 19a7 7 0 1 1 14 0M12 12V5M8 7l4-4 4 4",
  stop: "M6 6h12v12H6z", vol: "M4 9v6h4l5 4V5L8 9zM16.500 8.500a5 5 0 0 1 0 7",
  user: "M12 4a4 4 0 1 0 0 8 4 4 0 0 0 0-8M4.500 20a7.500 7.500 0 0 1 15 0", tag: "M4 4h8l8 8-8 8-8-8zM8 8v.01", device: "M5 5h14v10H5zM2.500 19h19",
  lock: "M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3", link: "M10 14a4 4 0 0 0 6 .4l3-3a4 4 0 0 0-5.700-5.700L12 7M14 10a4 4 0 0 0-6-.4l-3 3a4 4 0 0 0 5.700 5.700L12 17",
  play: "M7 5l12 7-12 7z", pause: "M8 5v14M16 5v14", next: "M5 5l10 7-10 7zM19 5v14", undo: "M9 7L4 12l5 5M4 12h10a5 5 0 0 1 5 5v1", clock: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M12 7v5l3 2",
  warn: "M12 4L2.500 20h19zM12 10v4M12 17v.01", star: "M12 4l2.400 5 5.600.700-4.100 3.800 1 5.500-4.900-2.700-4.900 2.700 1-5.500L4 9.700 9.600 9z", left: "M15 5l-7 7 7 7", right: "M9 5l7 7-7 7", up: "M5 15l7-7 7 7", down: "M5 9l7 7 7-7",
  plus: "M12 5v14M5 12h14", minus: "M5 12h14", x: "M6 6l12 12M18 6L6 18", off: "M4 4l16 16M10 6.500A9 9 0 0 1 21 12a13 13 0 0 1-2.500 3M6 8a13 13 0 0 0-3 4 9.500 9.500 0 0 0 12 5.300", foto: "M4 8h4l1.500-2.500h5L16 8h4v11H4zM12 10.500a3 3 0 1 0 0 6 3 3 0 0 0 0-6",
  video: "M3 7h12v10H3zM15 11l6-3v8l-6-3", stream: "M12 10.500a1.500 1.500 0 1 0 0 3 1.500 1.500 0 0 0 0-3M8 8a6 6 0 0 0 0 8M16 8a6 6 0 0 1 0 8M5 5a10 10 0 0 0 0 14M19 5a10 10 0 0 1 0 14", social: "M4 5h16v11H9l-5 4z", mic: "M12 3a3 3 0 0 0-3 3v5a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3M5 11a7 7 0 0 0 14 0M12 18v3",
  music: "M9 18V6l10-2v12M9 18a2.500 2.500 0 1 1-5 0 2.500 2.500 0 0 1 5 0M19 16a2.500 2.500 0 1 1-5 0 2.500 2.500 0 0 1 5 0", check: "M5 12.500l5 5L19 7", grid: "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z", info: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M12 11v5M12 8v.01", trophy: "M7 4h10v5a5 5 0 0 1-10 0zM7 6H4a3 3 0 0 0 3 4M17 6h3a3 3 0 0 1-3 4M12 14v4M8 20h8", gavel: "M4 20h9M13 4l6 6-4 4-6-6zM10 9l-6 6 2 2 6-6", target: "M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6",
};
const ico = (n) => svg`<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d=${ICONS[n]}></path></svg>`;

/** Event handler that redraws afterwards. */
const on = (fn) => (ev) => { fn(ev); draw(); };
/** Handler for an edit: shows the undo toast when something changed. */
const doing = (label, fn) => on(() => { const n = S.history.length; fn(); toast(S.history.length > n ? label : "Hier nicht möglich: schon gestartet oder am Rand", S.history.length > n); });
const toast = (text, canUndo = false) => { clearTimeout(toast.t); U.toast = { text, canUndo }; toast.t = setTimeout(() => { U.toast = null; draw(); }, 4500); };

const discOf = (e) => e.disc ?? (e.type === "award" ? "award" : "none");
const delayCls = (m) => (m >= 15 ? "very" : m >= 3 ? "late" : "");
const delayChip = (m, long = true) => html`<span class="delay ${delayCls(m)}">${ico("clock")}${Math.abs(m) < 1.5 ? "im Plan" : long ? `${mins(Math.abs(m))} ${m > 0 ? "Verzug" : "voraus"}` : `${signed(m)} min`}</span>`;
const headBar = (title, delay = true) => html`<div class="head"><h1>${title}</h1><div class="now"><span class="num">${clock(Math.floor(S.live))}</span>${delay ? delayChip(S.offset) : nothing}</div></div>`;
const legend = (phases = true) => html`<div class="legend">
  ${Object.entries(DISC).map(([d, n]) => html`<span data-d=${d}><i></i>${n}</span>`)}
  ${phases ? html`<span data-d="none"><i class="w"></i>Einfahren</span><span data-d="none"><i></i>Kür</span><span data-d="none"><i class="j"></i>Wertung</span>` : nothing}</div>`;
const step = (value, less, more, text = `${value} min`) => html`<span class="step"><button aria-label="weniger" @click=${less}>−</button><output>${text}</output><button aria-label="mehr" @click=${more}>+</button></span>`;
const seg = (options, value, pick) => html`<div class="seg">${options.map(([k, n]) => html`<button aria-pressed=${String(k === value)} @click=${on(() => pick(k))}>${n}</button>`)}</div>`;

/** Warm-up, act and judging of an entry to scale. */
const phases = (e, T = S.T) => {
  const t = T[e.id], len = Math.max(0.01, t.end - t.start), w = (m) => `width:${(m / len) * 100}%`;
  if (e.kind === "custom") return html`<div class="phases" data-d=${discOf(e)}><i class="ph-x"></i></div>`;
  let at = t.start + t.warm;
  return html`<div class="phases" data-d=${discOf(e)}><i class="ph-w" style=${w(t.warm)}></i>${e.slots.map((s, i) => {
    const q = T[s.id], next = e.slots[i + 1] && T[e.slots[i + 1].id], gap = Math.max(0, q.start - at), late = e.extraWarm?.some((g) => T[warmKey(e, g)]?.end === q.start), till = next ? Math.max(q.actEnd, Math.min(q.end, next.start)) : t.end;
    at = till;
    return s.kind === "break" ? html`<i class="ph-b" style=${w(q.end - q.start)}></i>` : html`<i class=${late ? "ph-w" : ""} style=${w(gap)}></i><i class="ph-a" data-d=${catOf(e, s).disc} style=${w(q.actEnd - q.start)}></i><i class="ph-j" data-d=${catOf(e, s).disc} style=${w(till - q.actEnd)}></i>`;
  })}</div>`;
};
const parseTime = (v) => { const [h, m] = v.split(":").map(Number); return h * 60 + m; };
/** What overlapping judging would win, or wins. */
const djGain = (e) => {
  const p = structuredClone(S.plan), o = p.entries.find((x) => x.id === e.id); o.overlap = !e.overlap;
  const T = compute(p, S.prog, S.now, S.base), d = Math.abs(T[e.id].end - S.T[e.id].end);
  return e.overlap ? `spart gerade ${mins(d)}` : `würde ${mins(d)} sparen`;
};
const statusText = { planned: "geplant", run: "läuft", judge: "Wertung", done: "beendet" };

/** When a category of a double jury warms up, and with whom. */
const warmPick = (e, m) => {
  const all = e.extraWarm ?? [], g = all.findIndex((x) => x.cats.includes(m.id)), names = (cats) => cats.map((c) => partOf(c).short).join(" und "), mates = g < 0 ? [] : all[g].cats.filter((c) => c !== m.id);
  return html`<select aria-label="Einfahren ${m.title}" ?disabled=${locked(e.id) || e.slots.find(isStart).cat === m.id} @change=${on((ev) => { Edit.warmWith(e.id, m.id, ev.target.value); toast("Einfahren geändert", true); })}><option value="start" ?selected=${g < 0}>alle zum Start</option><option value="first" ?selected=${g >= 0 && !!all[g].first}>am Anfang, allein${g >= 0 && all[g].first && mates.length ? ` mit ${names(mates)}` : ""}</option><option value="own" ?selected=${g >= 0 && !all[g].first}>vor 1. Kür${mates.length ? `, mit ${names(mates)}` : ""}</option>${all.filter((_, k) => k !== g).map((o) => html`<option value=${o.cats[0]}>zusammen mit ${names(o.cats)}</option>`)}</select>${g >= 0 && all[g].cats[0] === m.id ? step(all[g].min, doing("Einfahrzeit geändert", () => Edit.warmMin(e.id, g, -1)), doing("Einfahrzeit geändert", () => Edit.warmMin(e.id, g, 1))) : nothing}`;
};
const order = (e, slots) => html`<h3 style="margin:12px 0 4px">Startfolge</h3><ol>${slots.map((s) => {
  const q = S.T[s.id];
  return html`<li style=${q.status === "done" ? "opacity:.55" : ""}><time style="width:46px">${clock(q.start)}</time><span class="grow small"><b>${s.title}</b>${s.own || (slots === e.slots && s.cat) ? html` <span class="code" data-d=${catOf(e, s).disc}>${catOf(e, s).short}</span>` : nothing}<br>${s.kind === "break" ? `${s.dur} min` : s.riders}</span>
    <button ?disabled=${locked(s.id)} aria-label="früher" @click=${doing("Startfolge geändert", () => Edit.moveSlot(s.id, -1))}>${ico("up")}</button><button ?disabled=${locked(s.id)} aria-label="später" @click=${doing("Startfolge geändert", () => Edit.moveSlot(s.id, 1))}>${ico("down")}</button>
    <button ?disabled=${locked(s.id)} aria-label="5 min Pause davor" title="5 min Pause davor" @click=${doing("Pause eingefügt", () => Edit.breakBefore(s.id, 5))}>${ico("pause")}</button>${s.kind === "finalist" ? nothing : html`<button ?disabled=${locked(s.id)} aria-label="${s.kind === "break" ? "Pause löschen" : `„${s.title}“ abmelden`}" title=${s.kind === "break" ? "Pause löschen" : "Kür abmelden, der Rest rückt auf"} @click=${doing(s.kind === "break" ? "Pause gelöscht" : `„${s.title}“ abgemeldet`, () => Edit.slotOut(s.id))}>${ico("x")}</button>`}</li>`;
})}</ol>`;
/** Withdrawn acts of these categories, with the way back. */
const outs = (cats) => { const l = S.plan.out.filter((s) => cats.includes(s.own.id)); return l.length ? html`<h3 style="margin:12px 0 4px">Abgemeldet</h3>${l.map((s) => html`<div class="f"><span><s>${s.title}</s><br><small>${s.riders}</small></span><button class="btn small" @click=${on(() => { const ok = Edit.slotBack(s.id); toast(ok ? `„${s.title}“ startet wieder` : "Geht nicht mehr: Die Kategorie ist schon vorbei", ok); })}>Zurücknehmen</button></div>`)}` : nothing; };
const removeBtn = (id, e) => html`<button class="btn small" style="margin-top:12px;color:var(--bad)" @click=${on(() => { const back = !e.open && e.kind === "block", ok = Edit.remove(id); if (ok) U.sel = null; toast(!ok ? "Geht nicht: Eine Kür darin gehört zu einer Kategorie, die schon vorbei ist" : back ? `${e.short} ist nicht mehr im Zeitplan, die Küren bleiben erhalten` : "Gelöscht", ok); })}>${e.kind === "block" ? "Aus dem Zeitplan nehmen" : "Eintrag löschen"}</button>`;
/** Acts from other categories for a start block, e.g. late starters. */
const guestPick = (e) => html`<div class="f"><span>Kür aufnehmen</span><select aria-label="Kür aufnehmen" @change=${on((ev) => { const id = ev.target.value, ok = Edit.placeSlot(id, e.id, null); ev.target.value = ""; toast(ok ? "Kür startet jetzt hier" : "Hier nicht möglich", ok); })}><option value="">aus einer anderen Kategorie</option>${strandOf(S.plan, "main").filter((o) => o !== e && o.kind === "block" && !o.members && !o.final).map((o) => { const l = o.slots.filter((s) => s.kind === "act" && !locked(s.id)); return l.length ? html`<optgroup label=${o.title}>${l.map((s) => html`<option value=${s.id}>${s.title}, ${s.riders}</option>`)}</optgroup>` : nothing; })}</select></div>`;
/** One category of a double jury: its own times, and the way out. */
const partSheet = (e, m) => {
  const t = S.T[m.id], lock = locked(e.id), field = (label, key, min = 0) => html`<div class="f"><span>${label}</span>${step(m[key], doing(`${label} geändert`, () => Edit.add(m.id, key, -1, min)), doing(`${label} geändert`, () => Edit.add(m.id, key, 1, min)))}</div>`;
  const leave = (front) => doing(`${m.short} aus der Doppeljury genommen`, () => Edit.takeOut(m.id, front));
  return html`<aside class="sheet" aria-label="Eintrag bearbeiten"><header><div class="grow"><span class="code" data-d=${m.disc}>${m.short}</span> <span class="small muted">${statusText[t.status]}</span><h2 style="margin-top:5px">${m.title}</h2></div><button class="btn flat" aria-label="Schließen" @click=${on(() => (U.sel = null))}>${ico("x")}</button></header>
    <div class="f"><span>Zeit</span><b class="num">${clock(t.start)} – ${clock(t.end)}</b></div>${field("Kürzeit", "act", 1)}${field("Wertungszeit", "judge")}
    <div class="f"><span>Einfahren</span><span class="row wrap">${warmPick(e, m)}</span></div>
    <div class="dj"><p class="small">${ico("link")} Im Wechsel mit <b>${e.members.filter((x) => x !== m).map((x) => x.title).join(" und ")}</b></p>
      ${lock ? nothing : html`<div class="row wrap"><span class="small">Herausnehmen:</span><button class="btn small" @click=${leave(true)}>davor</button><button class="btn small" @click=${leave(false)}>dahinter</button><select aria-label="Tag" @change=${on((ev) => { const d = +ev.target.value; if (Edit.toDay(m.id, d, null)) { toast(`Auf ${dayName(d)} verschoben`, true); C[route()].days ? showDay(d) : (U.sel = null); } })}><option selected disabled>auf Tag</option>${S.days.map((_, i) => (i > LIVE && i !== S.day ? html`<option value=${i}>${dayName(i)}</option>` : nothing))}</select></div>`}
      <button class="btn small" @click=${on(() => (U.sel = e.id))}>Alle zusammen bearbeiten</button></div>
    ${order(e, e.slots.filter((s) => s.cat === m.id))}${outs([m.id])}${lock ? nothing : removeBtn(m.id, m)}</aside>`;
};

const sheet = () => {
  const e = U.sel && entry(U.sel);
  if (!e) return nothing;
  if (e.id !== U.sel) return partSheet(e, partOf(U.sel));
  const t = S.T[e.id], b = S.base[e.id], lock = locked(e.id), set = (patch, l) => doing(l ?? "Geändert", () => Edit.set(e.id, patch, l));
  const mode = e.anchor ? "anchor" : e.fixed != null ? "fixed" : e.earliest != null ? "earliest" : "flow";
  const modes = [["flow", "Fließt mit"], ["earliest", "Nicht vor"], ["fixed", "Fix"], ...(e.strand === "main" ? [] : [["anchor", "Gekoppelt"]])];
  const pickMode = (m) => {
    const r = notPast(Math.round(t.start / 5) * 5);
    Edit.set(e.id, { fixed: m === "fixed" ? r : null, earliest: m === "earliest" || (m === "flow" && e.strand !== "main") ? r : null, anchor: m === "anchor" ? { to: S.plan.entries.find((x) => x.strand === "main" && !locked(x.id) && !isEmpty(x)).id, lead: 10 } : undefined }, "Startregel geändert");
    toast("Startregel geändert", true);
  };
  const others = e.kind === "block" && !lock && !e.final && !e.open ? strandOf(S.plan, "main").filter((o) => o.id !== e.id && o.kind === "block" && !o.final && !o.open && !locked(o.id) && !isEmpty(o)) : [];
  const near = [...others].sort((a, b) => Math.abs(S.T[a.id].start - t.start) - Math.abs(S.T[b.id].start - t.start)).slice(0, 4);
  const text = (label, key) => html`<label class="f"><span>${label}</span><input class="tx" .value=${e[key] ?? ""} @change=${on((ev) => { Edit.set(e.id, { [key]: ev.target.value, ...(key === "title" ? { short: ev.target.value } : {}) }, label); toast(`${label} geändert`, true); })}></label>`;
  const by = e.type === "shift" ? 15 : 1, field = (label, key, min = 0) => html`<div class="f"><span>${label}</span>${step(Math.round(e[key]), doing(`${label} geändert`, () => Edit.add(e.id, key, -by, min)), doing(`${label} geändert`, () => Edit.add(e.id, key, by, min)), e[key] < 60 ? `${Math.round(e[key])} min` : mins(e[key]))}</div>`;
  return html`<aside class="sheet" aria-label="Eintrag bearbeiten">
    <header><div class="grow">${e.members ? html`<span class="row">${ico("link")}<span class="small muted">${statusText[t.status]}</span></span><h2 style="margin-top:5px">${e.members.length} Kategorien im Wechsel</h2>` : html`<span class="code" data-d=${discOf(e)}>${e.short}</span> <span class="small muted">${statusText[t.status]}</span><h2 style="margin-top:5px">${e.title}</h2>`}</div>
      <button class="btn flat" aria-label="Schließen" @click=${on(() => (U.sel = null))}>${ico("x")}</button></header>
    ${e.open ? html`${text("Name", "title")}<p class="small muted">Startblock ohne Kategorie. Jede Kür behält die Zeiten ihrer eigenen Kategorie.</p>` : nothing}${e.kind === "custom" ? html`${text("Name", "title")}${e.type === "shift" ? crew(e) : nothing}` : nothing}
    <div class="f"><span>Zeit</span><span class="num">${b ? html`<span class="muted">Soll ${clock(b.start)}</span> → ` : nothing}<b>${clock(t.start)} – ${clock(t.end)}</b></span></div>
    ${S.slack[e.id] != null && t.status !== "done" ? html`<div class="f"><span>Luft bis zum nächsten Fixpunkt</span><b>${mins(S.slack[e.id])}</b></div>` : nothing}
    ${e.kind === "block" ? html`${field(e.extraWarm?.length ? "Einfahrzeit zum Start" : "Einfahrzeit", "warm")}${e.members || e.open ? nothing : html`${field("Kürzeit", "act", 1)}${field("Wertungszeit", "judge")}`}` : field("Dauer", "dur", 1)}
    ${e.members ? html`<div class="dj"><p class="small"><b>Wann fährt wer ein?</b> Kategorien können sich eine Einfahrzeit teilen.</p>
      ${e.members.map((m) => html`<div class="wg"><button class="btn small grow" style="justify-content:start" @click=${on(() => (U.sel = m.id))}><span class="code" data-d=${m.disc}>${m.short}</span>${m.title}</button>${warmPick(e, m)}</div>`)}
      <label class="row"><input type="checkbox" .checked=${!!e.overlap} ?disabled=${lock} @change=${doing("Wertung umgestellt", () => Edit.set(e.id, { overlap: !e.overlap }))}><span class="grow">Nächste Kür startet, während der andere Tisch noch wertet<small>${djGain(e)}</small></span></label>
      ${lock ? nothing : html`<div class="row wrap"><button class="btn small" @click=${doing("Einfahren nacheinander", () => Edit.warmRow(e.id))}>Alle nacheinander einfahren</button><button class="btn small" @click=${doing("Reihenfolge neu gesetzt", () => Edit.repattern(e.id))}>Abwechselnd neu ordnen</button><button class="btn small" @click=${doing("Doppeljury aufgelöst", () => { const first = e.members[0].id; if (Edit.split(e.id)) U.sel = first; })}>Alle trennen</button></div>`}</div>`
    : near.length ? html`<div class="f"><span>Doppeljury bilden mit</span><span class="row wrap">${near.map((o) => html`<button class="btn small" @click=${doing("Doppeljury gebildet", () => { const first = S.T[o.id].start < t.start ? o.id : e.id; if (Edit.join([e.id, o.id])) U.sel = first; })}>${ico("plus")}${o.short}</button>`)}</span></div>` : nothing}
    ${lock ? html`<p class="small muted" style="padding:8px 0">Schon gestartet: Reihenfolge und Startregel sind gesperrt.</p>` : html`
      <div class="f"><span>Start</span>${seg(modes, mode, pickMode)}
        ${mode === "fixed" || mode === "earliest" ? html`<input type="time" aria-label="Uhrzeit" .value=${clock(e[mode])} @change=${on((ev) => ev.target.value && Edit.set(e.id, { [mode]: notPast(parseTime(ev.target.value)) }, "Uhrzeit"))}>` : nothing}
        ${mode === "anchor" ? html`<span class="row wrap">endet ${step(e.anchor.lead, set({ anchor: { to: e.anchor.to, lead: Math.max(0, e.anchor.lead - 5) } }), set({ anchor: { to: e.anchor.to, lead: e.anchor.lead + 5 } }))} vor
          <select aria-label="Bezugspunkt" .value=${e.anchor.to} @change=${on((ev) => Edit.set(e.id, { anchor: { ...e.anchor, to: ev.target.value } }, "Bezugspunkt"))}>${S.plan.entries.filter((x) => x.strand === "main" && !isEmpty(x)).flatMap((x) => [...(x.members ?? [x]).map((c) => html`<option value=${c.id} ?selected=${c.id === e.anchor.to}>${c.short}</option>`), ...(x.disc === "g" ? x.slots.filter(isStart).map((s) => html`<option value=${s.id} ?selected=${s.id === e.anchor.to}>${x.short}: ${s.club}</option>`) : [])])}</select></span>` : nothing}</div>
      <div class="f"><span>Tag</span><select aria-label="Tag" @change=${on((ev) => { const d = +ev.target.value; if (Edit.toDay(e.id, d, null)) { toast(`Auf ${dayName(d)} verschoben`, true); C[route()].days ? showDay(d) : (U.sel = null); } else toast("Hier nicht möglich"); })}>${S.days.map((_, i) => html`<option value=${i} ?selected=${i === S.day} ?disabled=${i < LIVE}>${dayName(i)}</option>`)}</select></div>
      <div class="f"><span>Position</span><span class="row"><button class="btn small" @click=${doing("Früher", () => Edit.move(e.id, -1))}>${ico("up")}früher</button><button class="btn small" @click=${doing("Später", () => Edit.move(e.id, 1))}>${ico("down")}später</button></span></div>
      ${e.kind === "custom" ? html`<div class="f"><span>Zeile</span><select aria-label="Zeile" @change=${on((ev) => { Edit.placeAt(e.id, ev.target.value, Math.round(t.start / 5) * 5, false); toast("In andere Zeile verschoben", true); })}>${S.plan.strands.map((s) => html`<option value=${s.id} ?selected=${s.id === e.strand}>${rowName(s)}</option>`)}</select></div>
      <div class="f"><span>Öffentlich sichtbar</span><button class="btn small" @click=${set({ internal: !e.internal }, "Sichtbarkeit")}>${e.internal ? html`${ico("off")}Nein, nur Orga` : html`${ico("check")}Ja`}</button></div>` : nothing}`}
    ${(e.links ?? []).map((l) => html`<div class="f"><span>${ico("link")} erst nach <b>${partOf(l.from)?.short}</b><br><small>${l.why}</small></span>${step(l.lag, set({ links: e.links.map((x) => (x === l ? { ...l, lag: Math.max(0, l.lag - 5) } : x)) }), set({ links: e.links.map((x) => (x === l ? { ...l, lag: l.lag + 5 } : x)) }))}</div>`)}
    ${e.strand === "main" && t.status !== "done" ? html`<div class="f"><span>Danach einfügen</span><span class="row wrap">
      ${[["Pause", "break", 10, { min: 5 }], ["Puffer", "buffer", 10, { min: 0 }], ["Siegerehrung", "award", 15, { min: 10 }]].map(([title, type, dur, x]) => html`<button class="btn small" @click=${doing(`${title} eingefügt`, () => Edit.insertAfter(e.id, { title, type, dur, ...x }))}>${ico("plus")}${title}</button>`)}</span></div>` : nothing}
    ${e.kind === "block" && !e.members && !e.final && t.status !== "done" ? guestPick(e) : nothing}
    ${e.slots.length ? order(e, e.slots) : nothing}${outs([e.id, ...(e.members ?? []).map((m) => m.id)])}
    ${e.type === "award" ? html`<a class="btn small" style="margin-top:12px" href="#siegerehrung">${ico("trophy")}${Award.places(e).length} Plätze planen</a>` : nothing}
    ${lock || e.members ? nothing : removeBtn(e.id, e)}
  </aside>`;
};

/** What the main hall is doing right now: {e, s, phase, key, from, to}. */
const current = () => {
  const e = strandOf(S.plan, "main").find((x) => S.prog[x.id]?.s != null && !(S.prog[x.id].e <= S.now) && !isEmpty(x));
  if (!e) return null;
  const t = S.T[e.id];
  if (e.kind === "custom") return { e, phase: e.title, key: "b", from: t.start, to: S.prog[e.id].s + e.dur };
  const g = e.extraWarm?.find((x) => { const w = S.T[warmKey(e, x)]; return w && w.start <= S.now && S.now < w.end; });
  if (g) return { e, phase: "Einfahren", key: "w", cats: g.cats, from: S.T[warmKey(e, g)].start, to: S.T[warmKey(e, g)].end };
  const s = e.slots.find((x) => S.T[x.id].status === "run") ?? e.slots.findLast((x) => S.T[x.id].status === "judge");
  if (!s) return { e, phase: "Einfahren", key: "w", from: t.start, to: Math.max(t.warmEnd, S.T[(e.slots.find((x) => !locked(x.id)) ?? e.slots[0]).id].start) };
  const q = S.T[s.id];
  if (s.kind === "break") return { e, s, phase: "Pause", key: "b", from: q.start, to: q.start + s.dur };
  return q.status === "run" ? { e, s, phase: "Kür", key: "a", from: begunAt(s) ?? S.now, wait: begunAt(s) == null, to: (begunAt(s) ?? S.now) + catOf(e, s).act } : { e, s, phase: "Wertung", key: "j", from: q.actEnd, to: q.end };
};
/** The next things in the main hall: acts and entries without acts. */
const upcoming = (n, plan = S.plan) => strandOf(plan, "main").flatMap((e) => (e.kind === "custom" ? [{ e, t: S.T[e.id].start }] : e.slots.map((s) => ({ e, s, t: S.T[s.id].start }))))
  .filter((x) => S.T[(x.s ?? x.e).id].status === "planned" && !(x.e.type === "buffer" && S.T[x.e.id].end - x.t < 1)).slice(0, n);

const keys = () => Object.keys(C);
const route = () => (C[location.hash.slice(1)] ? location.hash.slice(1) : "uebersicht");
const go = (d) => { const k = keys(), i = k.indexOf(route()); location.hash = k[(i + d + k.length) % k.length]; };
const SPEEDS = [1, 10, 60];
const proto = (c) => html`<nav class="proto" aria-label="Prototype controls">
  <button class="wide" aria-label="Previous mockup" @click=${() => go(-1)}>${ico("left")}</button>
  <a class="name" href="#uebersicht" aria-label="All mockups">${c.n ?? ico("grid")}<span>${c.name}</span></a>
  <button aria-label="Next mockup" @click=${() => go(1)}>${ico("right")}</button>
  <button class=${U.about ? "on" : ""} aria-label="About this mockup" ?hidden=${!c.f} @click=${on(() => (U.about = !U.about))}>${ico("info")}<span class="lbl">Features</span></button>
  <span class="sp"></span>
  <button aria-label=${U.playing ? "Pause simulation" : "Run simulation"} title="Simulated clock" @click=${on(() => (U.playing = !U.playing))}>${ico(U.playing ? "pause" : "play")}<span class="num">${clock(Math.floor(S.live))}</span></button>
  <button class="wide" aria-label="Simulation speed" title="Simulation speed" @click=${on(() => (U.speed = SPEEDS[(SPEEDS.indexOf(U.speed) + 1) % SPEEDS.length]))}>${U.speed}×</button>
  <button aria-label=${U.manual ? "Acts start by hand" : "Acts start by themselves"} title="Do acts start by themselves, or only with Weiter in mockup 15?" @click=${on(() => (U.manual = !U.manual))}>${ico(U.manual ? "user" : "next")}<span class="lbl">${U.manual ? "By hand" : "Auto"}</span></button>
  ${route() === "musik" ? html`<button title="Stands in for the jury lead and moderation" @click=${on(() => { const x = upcoming(1)[0]; if (x?.s && isStart(x.s) && juryState(juryOf(x.e, x.s)) !== "act") M.ready[x.s.id] = M.mod[x.s.id] = S.now; else toast("Gerade ist keine Kür dran"); })}>${ico("gavel")}<span class="lbl">Others ready</span></button>` : nothing}
  <button aria-label="Add 5 minutes of delay" title="Something goes wrong: 5 minutes lost" @click=${on(() => { advance(S.live + 5, false); toast("5 Minuten verloren"); })}>+5<span class="lbl">min delay</span></button>
  <button aria-label="Jump one hour ahead" title="Jump one hour ahead" @click=${on(() => { for (let i = 0; i < 12; i++) advance(S.live + 5); })}>${ico("next")}<span class="lbl">1 h</span></button>
  <button aria-label="Undo" ?disabled=${!S.history.length} @click=${on(() => toast(`Rückgängig: ${undo()}`))}>${ico("undo")}<span class="lbl">Undo</span></button>
  <button aria-label="Reset demo" title="Reset demo" @click=${on(() => { reset(); U.sel = null; toast("Demo zurückgesetzt"); })}>↻<span class="lbl">Reset</span></button>
</nav>`;

const draw = () => {
  const c = C[route()];
  document.title = `${c.name} – Zeitplan Prototypen`;
  U.ro = !!c.ro;
  render(html`<main class="v-${route()} ${U.ro ? "ro" : ""}">${c.view()}</main>${U.ro ? TL.info() : sheet()}
    ${U.about && c.f ? html`<section class="about"><b>${c.n} ${c.name}</b><p style="margin-top:6px">${c.q}</p><dl>${c.f.map(([k, t]) => html`<dt>${k}</dt><dd>${t}</dd>`)}</dl></section>` : nothing}
    ${U.toast ? html`<div class="toast" role="status"><span>${U.toast.text}</span>${U.toast.canUndo ? html`<button @click=${on(() => { undo(); U.toast = null; })}>Rückgängig</button>` : html`<span></span>`}</div>` : nothing}
    ${proto(c)}`, document.getElementById("app"));
  c.after?.();
};
const start = () => {
  reset();
  addEventListener("hashchange", () => { U.sel = null; U.about = false; U.dlg = null; TL.close(); if (!C[route()].days && S.day !== LIVE) showDay(LIVE); C[route()].enter?.(); scrollTo(0, 0); draw(); });
  addEventListener("resize", draw);
  addEventListener("keydown", (ev) => {
    if (ev.target.matches("input,select,textarea") && ev.key !== "Escape") return;
    if (ev.key === "Escape") { U.sel = null; TL.close(); U.dlg = null; U.about = false; draw(); }
    if ((ev.ctrlKey || ev.metaKey) && ev.key === "z" && S.history.length) { ev.preventDefault(); toast(`Rückgängig: ${undo()}`); draw(); }
  });
  C[route()].enter?.();
  draw();
  setInterval(() => { if (U.playing && !U.drag && !TL.add && !TL.row) { advance(S.live + (U.speed * 0.5) / 60, !U.manual); if (U.manual) Music.tick(); draw(); } }, 500);
};
