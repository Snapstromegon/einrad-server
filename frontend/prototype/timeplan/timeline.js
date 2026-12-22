// Editing tools shared by both Schnittplatz versions: dragging, inserting, markers, double juries.
const TL = { ripple: true, pick: new Set(), add: null, row: null, closed: new Set(["h4"]) };
{
  /** Touch has no reliable dblclick: true for the second of two quick taps on the same spot. */
  let tapped = null;
  TL.twice = (ev) => { if (ev.pointerType !== "touch") return false; const l = tapped, hit = l && ev.timeStamp - l.t < 450 && Math.hypot(ev.clientX - l.x, ev.clientY - l.y) < 30; tapped = hit ? null : { t: ev.timeStamp, x: ev.clientX, y: ev.clientY }; return hit; };
  /** Ctrl+wheel (also a trackpad pinch) and two fingers zoom; everything else scrolls. `to(z, px)` keeps the time at `px`. */
  TL.zoom = (scroll, vert, z, to) => {
    const px = (x, y) => { const r = document.querySelector(scroll).getBoundingClientRect(); return vert ? y - r.top : x - r.left; };
    const wheel = (ev) => { if (!ev.ctrlKey && !ev.metaKey) return; ev.preventDefault(); to(z() * Math.exp(-Math.max(-25, Math.min(25, ev.deltaY * (ev.deltaMode ? 16 : 1))) * 0.01), px(ev.clientX, ev.clientY)); };
    const pinch = (ev) => {
      if (ev.touches.length !== 2) return;
      ev.preventDefault();
      const far = ([a, b]) => Math.max(20, Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY)), d0 = far(ev.touches), z0 = z(), opt = { passive: false };
      const move = (m) => { if (m.touches.length !== 2) return; m.preventDefault(); const [a, b] = m.touches; to((z0 * far(m.touches)) / d0, px((a.clientX + b.clientX) / 2, (a.clientY + b.clientY) / 2)); };
      // On the touched elements themselves: redrawing may take them off the page, then nothing bubbles any more.
      const on = [...ev.touches].map((t) => t.target), end = () => { for (const el of on) { el.removeEventListener("touchmove", move, opt); el.removeEventListener("touchend", end); el.removeEventListener("touchcancel", end); } };
      for (const el of on) { el.addEventListener("touchmove", move, opt); el.addEventListener("touchend", end); el.addEventListener("touchcancel", end); }
    };
    return { wheel: { passive: false, handleEvent: wheel }, pinch: { passive: false, handleEvent: pinch } };
  };
  TL.close = () => { TL.add = null; TL.row = null; TL.pick.clear(); };
  TL.toggle = (id) => { TL.closed.has(id) ? TL.closed.delete(id) : TL.closed.add(id); };
  /** Halls with their rows, as both timelines lay them out. */
  TL.halls = () => S.plan.halls.map((h) => ({ ...h, closed: TL.closed.has(h.id), rows: S.plan.strands.filter((s) => s.hall === h.id) }));
  /** Entries of one row that overlap share its space: id -> [lane, lanes]. */
  TL.lanes = (list, T = S.T) => {
    const out = {}; let group = [], end = -1;
    const flush = () => { const n = Math.max(0, ...group.map((e) => out[e.id][0] + 1)); for (const e of group) out[e.id][1] = n; group = []; };
    for (const e of [...list].sort((a, b) => T[a.id].start - T[b.id].start)) {
      const t = T[e.id];
      if (t.start >= end - 0.5) flush();
      const used = group.filter((o) => T[o.id].end > t.start + 0.5).map((o) => out[o.id][0]);
      let n = 0; while (used.includes(n)) n++;
      out[e.id] = [n, 1]; group.push(e); end = Math.max(end, t.end);
    }
    flush();
    return out;
  };
  TL.days = (then) => html`<div class="seg days">${S.days.map((_, i) => html`<button aria-pressed=${String(!then && i === S.day)} @click=${on(() => { TL.close(); U.sel = null; showDay(i); then?.(); })}>${i === LIVE ? html`<i class="live-dot" title="Läuft gerade"></i>` : nothing}${dateOf(i).toLocaleDateString("de-DE", { weekday: "short", day: "numeric" }).replace(".,", "")}</button>`)}</div>`;
  const snap = (t) => Math.round(t / 5) * 5;
  /** Where a drag lands: {kind, at, ...}. `g` is the view's geometry: {z(), strandAt(cross)}. */
  TL.target = (g) => {
    const d = U.drag;
    if (d.kind === "mark") return { at: Math.round((d.t0 + d.dt) * 1) };
    if (d.kind === "slot") {
      const [home, s] = slotOf(d.id), q = S.T[s.id], mid = q.start + d.dt + (q.actEnd - q.start) / 2;
      const main = strandOf(S.plan, "main").filter((e) => !isEmpty(e)), over = main.find((e) => S.T[e.id].start <= mid && S.T[e.id].end > mid);
      const e = over && over.kind === "block" && !over.members && !over.final && !home.members && !home.final && S.T[over.id].status !== "done" ? over : home;
      const free = e.slots.filter((x) => !locked(x.id)), before = free.find((x) => x.id !== s.id && (S.T[x.id].start + S.T[x.id].actEnd) / 2 > mid);
      return { slot: true, into: e.id, before: before?.id ?? null, at: before ? S.T[before.id].start : S.T[e.id].end };
    }
    const e = partOf(d.id), t = S.T[d.id], start = t.start + d.dt, group = entry(d.id);
    // A category let go inside its own double jury stays there.
    if (group !== e && (start + (t.end - t.start) / 2 - S.T[group.id].start) * (start + (t.end - t.start) / 2 - S.T[group.id].end) < 0) return { stay: true };
    const strand = e.kind === "block" ? "main" : g.strandAt(d.cross);
    if (strand === "main" && TL.ripple && (group !== e || e.fixed == null)) {
      const before = Edit.beforeAt(e.id, strand, start);
      return { strand, start, ripple: true, at: before ? S.T[before].start : S.T[strandOf(S.plan, "main").at(-1)?.id]?.end ?? DAY0 };
    }
    const near = S.plan.entries.filter((o) => o.id !== e.id).flatMap((o) => [S.T[o.id].start, S.T[o.id].end]).find((v) => Math.abs(v - start) * g.z() < 7);
    const at = notPast(near ?? snap(start));
    return { strand, start: at, at };
  };
  /** Starts a mouse drag. Touch scrolls instead and edits through the sheet. */
  TL.down = (ev, g, id, kind) => {
    if (U.ro || ev.pointerType === "touch" || ev.button) return;
    ev.preventDefault(); ev.stopPropagation();
    const inner = document.querySelector(g.inner), scroll = document.querySelector(g.scroll), vert = g.axis === "y";
    const pos = (m) => { const r = inner.getBoundingClientRect(); return vert ? [m.clientY - r.top, m.clientX - r.left] : [m.clientX - r.left, m.clientY - r.top]; };
    const [p0, c0] = pos(ev), e = kind === "slot" ? slotOf(id)[0] : kind === "mark" ? null : entry(id), m0 = kind === "mark" ? S.plan.markers.find((m) => m.id === id) : null;
    const size = kind === "warm" ? e.warm : kind === "dur" ? e.dur : 0;
    const d = (U.drag = { id, kind, dt: 0, cross: c0, moved: false, t0: m0 && markT(m0) });
    let last = ev, timer;
    const move = (m) => {
      last = m;
      const [p, c] = pos(m); d.dt = (p - p0) / g.z(); d.cross = c; d.moved ||= Math.abs(p - p0) > 4 || Math.abs(c - c0) > 24;
      if (kind === "warm" || kind === "dur") d.value = Math.max(kind === "warm" ? 0 : 5, Math.round(size + d.dt));
      draw();
    };
    // Scroll along when the pointer nears the edge.
    timer = setInterval(() => {
      const r = scroll.getBoundingClientRect(), a = vert ? last.clientY - r.top : last.clientX - r.left, len = vert ? r.height : r.width, by = a < 40 ? -14 : a > len - 40 ? 14 : 0;
      if (by && d.moved) { vert ? (scroll.scrollTop += by) : (scroll.scrollLeft += by); move(last); }
    }, 30);
    const up = (m) => {
      clearInterval(timer); removeEventListener("pointermove", move); removeEventListener("pointerup", up); removeEventListener("pointercancel", up);
      const to = d.moved && ["move", "slot", "mark"].includes(kind) ? TL.target(g) : null;
      U.drag = null;
      // The click that ends a drag may land on the free track behind and would open the insert box.
      const eat = (c) => c.stopPropagation();
      addEventListener("click", eat, { capture: true, once: true }); setTimeout(() => removeEventListener("click", eat, true));
      if (!d.moved) TL.click(m, id, kind);
      else if (kind === "mark") { Edit.mark(m0.to ? { ...m0, off: m0.off + Math.round(d.dt) } : { ...m0, t: to.at }); toast("Marker verschoben", true); }
      else if (kind === "warm" || kind === "dur") { Edit.set(id, { [kind]: d.value }, "Länge geändert"); toast(`${kind === "warm" ? "Einfahrzeit" : "Dauer"}: ${d.value} min`, true); }
      else if (to?.stay) toast("Bleibt in der Doppeljury. Zum Herausnehmen davor oder dahinter ziehen");
      else if (locked(id) || (kind === "move" && locked(e.id))) toast("Läuft schon: nicht verschiebbar");
      else if (kind === "slot") { const from = slotOf(id)[0], ok = to.before !== id && Edit.placeSlot(id, to.into, to.before); toast(!ok ? "Hier nicht möglich" : to.into === from.id ? "Startfolge geändert" : `Startet jetzt in ${entry(to.into).short}`, !!ok); }
      else { const out = e.id !== id && partOf(id).short; Edit.placeAt(id, to.strand, to.start, !to.ripple); toast(out ? `${out} aus der Doppeljury genommen, startet ${clock(S.T[id].start)}` : to.ripple ? `${e.short} neu einsortiert, der Rest rückt nach` : `${e.short} ${entry(id).fixed != null ? "ist jetzt fix um" : "startet nicht vor"} ${clock(to.at)}`, true); }
      draw();
    };
    addEventListener("pointermove", move); addEventListener("pointerup", up); addEventListener("pointercancel", up);
  };
  TL.click = (ev, id, kind) => {
    if (U.ro) { if (kind === "mark") { const m = S.plan.markers.find((x) => x.id === id); return toast(`${clock(markT(m))} ${m.text}`); } const s = kind === "slot" && slotOf(id)[1]; TL.act = s ? id : null; U.sel = s ? s.cat ?? slotOf(id)[0].id : id; return; }
    if (kind === "mark") { const m = S.plan.markers.find((x) => x.id === id); TL.open(ev, { mid: id, type: "marker", kind: m.kind, title: m.text, t: markT(m), to: m.to }); return; }
    const e = kind === "slot" ? slotOf(id)[0] : entry(id);
    if ((ev.shiftKey || ev.ctrlKey || ev.metaKey) && e.kind === "block") { if (locked(e.id) || e.final || e.open) return toast("Geht nur mit Kategorien, die noch nicht laufen"); TL.pick.has(e.id) ? TL.pick.delete(e.id) : TL.pick.add(e.id); return; }
    TL.add = null; TL.row = null; U.sel = kind === "slot" ? slotOf(id)[1].cat ?? e.id : id;
  };
  /** Click for touch and keyboard, where no drag started. */
  TL.tap = (id, kind = "move") => on((ev) => { ev.stopPropagation(); if (U.ro || ev.pointerType === "touch" || ev.detail === 0) TL.click(ev, id, kind); });
  TL.open = (ev, a) => { U.sel = null; TL.row = null; TL.add = { dur: 10, title: "", x: Math.min(ev.clientX, innerWidth - 350), y: Math.min(ev.clientY + 10, innerHeight - 400), ...a }; setTimeout(() => document.querySelector(".pop input[name=title]")?.focus({ preventScroll: true })); };
  /** Opens the insert box for a time in a row ("mark": the marker lane). */
  TL.insert = (ev, strand, t) => { if (U.ro) return; t = Math.round(t); if (t < S.now) return toast("Liegt schon in der Vergangenheit"); TL.open(ev, { strand, t: strand === "main" ? t : snap(t), type: strand === "mark" ? "marker" : TYPES[rowOf(strand).kind][0][0], dur: strand === "mark" ? 0 : TYPES[rowOf(strand).kind][0][2], kind: "note" }); };

  const TYPES = { main: [["break", "Pause", 10], ["buffer", "Puffer", 10], ["award", "Siegerehrung", 15], ["show", "Programmpunkt", 10], ["meeting", "Intern", 10], ["cat", "Kategorie oder Finale", 0], ["open", "Startblock ohne Kategorie", 0]], warm: [["openwarm", "Offenes Einfahren", 20], ["clubwarm", "Vereinsslot", 15], ["closed", "Gesperrt", 15]], free: [["meeting", "Intern", 15], ["show", "Programmpunkt", 15], ["press", "Presse", 15]], shift: [["shift", "Schicht", 120], ["meeting", "Besprechung", 15]] };
  const NAMES = { free: "Programm und Intern", warm: "Einfahren", shift: "Schichten" };
  const KINDS = [["note", "Notiz", "info"], ["frist", "Frist", "clock"], ["foto", "Foto", "foto"], ["video", "Video", "video"], ["stream", "Stream", "stream"], ["social", "Social", "social"]];
  TL.pop = () => {
    const a = TL.add;
    if (!a) return nothing;
    const types = TYPES[rowOf(a.strand)?.kind], over = strandOf(S.plan, "main").find((e) => S.T[e.id].start <= a.t && S.T[e.id].end > a.t && !isEmpty(e)), next = a.strand === "main" && over?.kind === "block" && over.slots.find((s) => !locked(s.id) && S.T[s.id].end > a.t && s !== over.slots.find((x) => !locked(x.id)));
    const name = types?.find((t) => t[0] === a.type)?.[1];
    const save = (inside) => {
      const title = a.title.trim() || name || "Notiz";
      if (a.type === "marker") { const to = a.to; Edit.mark({ id: a.mid, kind: a.kind, text: title, ...(to ? { to, off: Math.round(a.t - S.T[to].start) } : { t: Math.round(a.t) }) }); toast(a.mid ? "Marker geändert" : "Marker gesetzt", true); }
      else if (["cat", "open"].includes(a.type)) {
        const before = strandOf(S.plan, "main").find((e) => !locked(e.id) && !isEmpty(e) && (S.T[e.id].start + S.T[e.id].end) / 2 > a.t)?.id ?? null;
        if (a.type === "cat") { const x = S.plan.pool.find((e) => e.id === a.cat) ?? S.plan.pool[0]; if (!x) return toast("Alles ist schon im Zeitplan"); TL.plan(x, S.day, before); }
        else { const id = `n${++newId}`, name = a.title.trim() || "Nachstarter"; edit("Startblock angelegt", (p) => { p.entries.splice(before ? p.entries.findIndex((o) => o.id === before) : p.entries.findLastIndex((o) => o.strand === "main") + 1, 0, { id, short: name, title: name, kind: "block", open: true, heat: null, strand: "main", warm: 0, act: 3, judge: 4, slots: [] }); }); U.sel = id; toast(`${name} angelegt. Wähle jetzt, wer hier startet`, true); }
      }
      else if (inside) { Edit.breakBefore(next.id, a.dur, title); toast(`${title} vor „${next.title}“ eingefügt`, true); }
      else {
        const x = { title, type: a.type, dur: a.dur, min: a.type === "buffer" ? 0 : Math.min(5, a.dur), internal: ["meeting", "shift"].includes(a.type), ...(a.type === "clubwarm" ? { club: a.club ?? CLUBS[0], title: a.title.trim() || a.club || CLUBS[0] } : {}) };
        const before = a.strand === "main" ? strandOf(S.plan, "main").find((e) => !locked(e.id) && !isEmpty(e) && (S.T[e.id].start + S.T[e.id].end) / 2 > a.t) : null;
        edit("Eingefügt", (p) => { const e = { id: `n${++newId}`, short: x.title, kind: "custom", slots: [], strand: a.strand, ...x, ...(a.strand === "main" && strandOf(p, "main").length ? {} : { earliest: notPast(a.t) }) }; if (a.type === "shift") { e.who = idsOf(p, a.who ?? ""); e.need = Math.max(1, e.who.length); } p.entries.splice(before ? p.entries.findIndex((o) => o.id === before.id) : a.strand === "main" ? p.entries.findLastIndex((o) => o.strand === "main") + 1 : p.entries.length, 0, e); });
        toast(`${x.title} eingefügt`, true);
      }
      TL.add = null;
    };
    return html`<form class="pop" style="--x:${Math.max(8, a.x)}px;--y:${Math.max(8, a.y)}px" @submit=${on((ev) => { ev.preventDefault(); save(false); })}>
      <div class="row"><b class="grow num">${a.mid ? "Marker" : a.strand === "mark" || !a.strand ? "Neuer Marker" : rowName(rowOf(a.strand))} ${clock(a.t)}</b><button type="button" class="btn flat small" aria-label="Schließen" @click=${on(() => (TL.add = null))}>${ico("x")}</button></div>
      <div class="kinds">${a.type === "marker" ? KINDS.map(([k, n, i]) => html`<button type="button" aria-pressed=${String(a.kind === k)} @click=${on(() => (a.kind = k))}>${ico(i)}${n}</button>`) : types.map(([k, n, d]) => html`<button type="button" aria-pressed=${String(a.type === k)} @click=${on(() => { a.type = k; a.dur = d; })}>${n}</button>`)}${a.strand && a.strand !== "mark" ? html`<button type="button" aria-pressed="false" @click=${on(() => { a.type = "marker"; a.strand = "mark"; a.kind = "note"; })}>${ico("info")}Marker</button>` : nothing}</div>
      ${a.type === "clubwarm" ? html`<select aria-label="Verein" @change=${on((ev) => (a.club = ev.target.value))}>${CLUBS.map((c) => html`<option ?selected=${c === a.club}>${c}</option>`)}</select>` : nothing}
      ${a.type === "cat" ? (S.plan.pool.length ? html`<select aria-label="Kategorie oder Finale" @change=${on((ev) => (a.cat = ev.target.value))}>${S.plan.pool.map((e) => html`<option value=${e.id} ?selected=${e.id === a.cat}>${e.title}</option>`)}</select>` : html`<p class="small muted">Alle Kategorien und Finals sind im Zeitplan.</p>`) : html`<input name="title" aria-label="Bezeichnung" placeholder=${a.type === "marker" ? "Was ist hier wichtig?" : a.type === "open" ? "z. B. Nachstarter" : name} .value=${a.title} @input=${on((ev) => (a.title = ev.target.value))}>`}
      ${a.type === "shift" ? html`<input aria-label="Wer" list="helpers" placeholder="Wer? Mehrere mit Komma, leer: offen" .value=${a.who ?? ""} @input=${on((ev) => (a.who = ev.target.value))}><datalist id="helpers">${S.plan.people.map((p) => html`<option>${p.name}</option>`)}</datalist>` : nothing}
      ${a.type === "marker" ? html`${over || a.to ? html`<label class="row"><input type="checkbox" .checked=${!!a.to} @change=${on(() => (a.to = a.to ? undefined : over?.id))}>Wandert mit ${entry(a.to ?? over.id)?.short}</label>` : nothing}` : ["cat", "open"].includes(a.type) ? nothing : html`<div class="row">Dauer ${step(a.dur, on(() => (a.dur = Math.max(5, a.dur - (a.type === "shift" ? 30 : 5)))), on(() => (a.dur += a.type === "shift" ? 30 : 5)), a.dur < 60 ? `${a.dur} min` : mins(a.dur))}<small>bis ${clock(a.t + a.dur)}</small></div>`}
      <div class="row wrap"><button class="btn go">${a.mid ? "Speichern" : next && a.type === "break" ? "Zwischen den Kategorien" : "Einfügen"}</button>
        ${next && a.type === "break" ? html`<button type="button" class="btn" @click=${on(() => save(true))}>Vor „${next.title}“</button>` : nothing}
        ${a.mid ? html`<button type="button" class="btn" style="color:var(--bad)" @click=${on(() => { Edit.unmark(a.mid); TL.add = null; toast("Marker gelöscht", true); })}>Löschen</button>` : nothing}</div></form>`;
  };
  /** Adding a row to a hall, or renaming one. */
  TL.openRow = (ev, r) => { if (U.ro) return; U.sel = null; TL.add = null; TL.row = { kind: "free", name: "", hallName: "", x: Math.min(ev.clientX, innerWidth - 350), y: Math.min(ev.clientY + 10, innerHeight - (r.kind === "shift" ? 540 : 380)), ...r }; setTimeout(() => document.querySelector(".pop input")?.focus({ preventScroll: true })); };
  TL.rowPop = () => {
    const r = TL.row;
    if (!r) return nothing;
    const n = r.id && S.days.reduce((m, d) => m + strandOf(d.plan, r.id).length, 0), area = !r.id && !r.hall;
    return html`<form class="pop" style="--x:${Math.max(8, r.x)}px;--y:${Math.max(8, r.y)}px" @submit=${on((ev) => { ev.preventDefault(); if (area && !r.hallName.trim()) return toast("Der Bereich braucht einen Namen"); Edit.row({ ...r, name: r.name.trim() || NAMES[r.kind] || r.name }); if (r.hall) TL.closed.delete(r.hall); toast(r.id ? "Zeile geändert" : "Zeile angelegt, gilt für alle Tage", true); TL.row = null; })}>
      <div class="row"><b class="grow">${r.id ? "Zeile bearbeiten" : area ? "Neuer Bereich" : `Neue Zeile in ${S.plan.halls.find((h) => h.id === r.hall).name}`}</b><button type="button" class="btn flat small" aria-label="Schließen" @click=${on(() => (TL.row = null))}>${ico("x")}</button></div>
      ${area ? html`<input class="tx" aria-label="Name des Bereichs" placeholder="Bereich, z. B. Verpflegung" .value=${r.hallName} @input=${on((ev) => (r.hallName = ev.target.value))}>` : nothing}
      <input class="tx" aria-label="Name der Zeile" placeholder="Zeile, z. B. Foodtruck 2" .value=${r.name} @input=${on((ev) => (r.name = ev.target.value))}>
      ${r.id ? nothing : html`<div class="kinds">${Object.entries(NAMES).map(([k, t]) => html`<button type="button" aria-pressed=${String(r.kind === k)} @click=${on(() => (r.kind = k))}>${t}</button>`)}</div>`}
      ${r.kind === "shift" ? chips(Object.keys(TEAMS), (k) => r.roles?.includes(k), (k) => (r.roles = r.roles?.includes(k) ? r.roles.filter((x) => x !== k) : [...(r.roles ?? []), k]), "Gibt die Rollen") : nothing}
      <div class="row wrap"><button class="btn go">${r.id ? "Speichern" : "Anlegen"}</button>${r.id && r.id !== "main" ? html`<button type="button" class="btn" style="color:var(--bad)" @click=${on(() => { Edit.dropRow(r.id); TL.row = null; toast("Zeile gelöscht", true); })}>Löschen${n ? ` mit ${n} Einträgen` : ""}</button>` : nothing}</div></form>`;
  };
  TL.fold = (id, name, closed) => html`<button class="fold2" aria-expanded=${String(!closed)} aria-label="${name} ${closed ? "aufklappen" : "einklappen"}" title=${closed ? "Aufklappen" : "Einklappen"} @click=${on((ev) => { ev.stopPropagation(); TL.toggle(id); })}>${ico(closed ? "right" : "down")}</button>`;
  TL.picked = () => {
    const ids = [...TL.pick].filter((id) => S.plan.entries.some((e) => e.id === id)).sort((a, b) => S.T[a].start - S.T[b].start);
    if (!ids.length) return nothing;
    const es = ids.map(entry), pat = ids.length > 1 ? interleave(es.flatMap((e) => e.members ?? [e]), es.flatMap((e) => e.slots.filter(isStart).map((s) => ({ cat: s.cat ?? e.id, m: catOf(e, s) })))) : [];
    return html`<div class="picked"><span><b>${es.map((e) => e.short).join(", ")}</b>${pat.length ? html`<span class="pat">${pat.map((s) => html`<span class="code" data-d=${s.m.disc}>${s.m.short}</span>`)}</span>` : html`<small>Mit Umschalt+Klick weitere Kategorien wählen</small>`}</span>
      <button class="btn go small" ?disabled=${ids.length < 2} @click=${doing("Doppeljury gebildet", () => { if (Edit.join(ids)) { U.sel = ids[0]; TL.pick.clear(); } })}>Doppeljury bilden</button><button class="btn small" aria-label="Auswahl aufheben" @click=${on(() => TL.pick.clear())}>${ico("x")}</button></div>`;
  };
  TL.bar = () => U.ro ? TL.layouts() : html`<button class="btn small" @click=${on((ev) => TL.insert(ev, "main", Math.max(DAY0, S.now) + 5))}>${ico("plus")}Eintrag</button><button class="btn small" @click=${on((ev) => TL.insert(ev, "mark", Math.max(DAY0, S.now) + 5))}>${ico("plus")}Marker</button><button class="btn small" @click=${on((ev) => TL.openRow(ev, {}))}>${ico("plus")}Bereich</button>
    <span class="desk">${seg([[true, "Nachrücken"], [false, "Frei setzen"]], TL.ripple, (v) => (TL.ripple = v))}</span>${TL.release()}`;
  TL.conflicts = (show) => U.ro ? nothing : html`<div class="under">${S.conflicts.map((c) => html`<button class="alert ${c.level}" @click=${on(() => { U.sel = c.id; show(S.T[c.id].start); })}>${ico("warn")}${c.text}</button>`)}</div>${TL.todo()}`;
  /** A category or final from the pool gets its place. */
  TL.plan = (e, day, before = null) => { const ok = Edit.plan(e.id, day, before); if (ok) { showDay(day); U.sel = e.id; } toast(ok ? `${e.short} startet am ${dayName(day)} um ${clock(S.T[e.id].start)}${before ? "" : ", als Letztes. Zieh es an die richtige Stelle"}` : "Der Tag ist vorbei", ok); };
  /** What the whole event still lacks. `drag` makes the items draggable (mockup 12). */
  TL.todo = (drag) => {
    const { pool } = S.plan, warn = eventWarnings();
    if (!pool.length && !warn.length) return nothing;
    const day = Math.max(S.day, LIVE), n = (e) => (e.skip ? "Küren starten direkt im Finale" : e.final ? `${e.slots.length} Finalplätze` : `${e.slots.length} ${e.slots.length === 1 ? "Kür" : "Küren"}`);
    return html`<section class="panel td"><h2>Ganze Veranstaltung</h2>${pool.length ? html`<h3>Nicht im Zeitplan <span class="chip warn">${pool.length}</span></h3><div class="tdl">${pool.map((e) => html`<div data-pool=${e.id} draggable=${String(!!drag)} @dragstart=${(ev) => { ev.dataTransfer.setData("text/plain", e.id); drag?.(e.id); }} @dragend=${on(() => drag?.(null))}><span class="code" data-d=${discOf(e)}>${e.short}</span><span class="grow">${e.title}<small>${n(e)}</small></span><button class="btn small" title="Am ${dayName(day)} einplanen, als Letztes" @click=${on(() => TL.plan(e, day))}>Einplanen</button></div>`)}</div>` : nothing}${warn.length ? html`<details ?open=${!drag}><summary>${warn.length} ${warn.length === 1 ? "Hinweis" : "Hinweise"}</summary>${warn.map((t) => html`<div class="alert">${ico("warn")}<span>${t}</span></div>`)}</details>` : nothing}</section>`;
  };
  /** Release of start list and timeplan, once for the whole event. */
  TL.release = () => {
    const n = S.plan.pool.length + eventWarnings().length;
    return html`<button class="btn small rel ${S.pub ? "on" : ""}" title="Freigabe von Startliste und Zeitplan" @click=${on(() => { U.sel = null; TL.close(); U.dlg = "pub"; })}>${ico(S.pub ? "check" : "off")}${S.pub ? "Öffentlich" : "Nur fürs Team"}</button>${U.dlg !== "pub" ? nothing : Live.dlg(S.pub ? "Freigabe zurückziehen?" : "Startliste und Zeitplan freigeben?", html`<p>${S.pub ? "Besucher und Vereine sehen dann weder Startliste noch Zeitplan, bis du sie wieder freigibst." : "Alle sehen dann die Startliste und den Zeitplan aller Tage, ohne interne Einträge. Spätere Änderungen sind sofort sichtbar."}</p>${!S.pub && n ? html`<div class="alert" style="margin-top:12px">${ico("warn")}<span>${n} ${n === 1 ? "Punkt ist" : "Punkte sind"} noch offen, siehe „Ganze Veranstaltung“ auf dieser Seite.</span></div>` : nothing}<div class="row" style="margin-top:16px"><button class="btn go" @click=${on(() => { S.pub = !S.pub; U.dlg = null; toast(S.pub ? "Startliste und Zeitplan sind öffentlich" : "Nur noch das Team sieht Startliste und Zeitplan"); })}>${S.pub ? "Zurückziehen" : "Freigeben"}</button><button class="btn" @click=${on(() => (U.dlg = null))}>Abbrechen</button></div>`)}`;
  };
  TL.icon = (k) => ico(KINDS.find((x) => x[0] === k)[2]);
}
