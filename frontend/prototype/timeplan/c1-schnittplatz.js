// 1: the day as tracks and clips, like a video editor.
{
  const V = { z: 1.8, follow: false, event: false };
  const k = Math.min(1.6, Math.max(1, (innerHeight - 440) / 330)); // taller tracks on tall screens
  const x = (t) => (t - DAY0) * V.z;
  const SIZE = { main: 124 * k, warm: 72 * k, free: 60, shift: 56 };
  /** Where every hall and row sits: closed ones shrink to a strip that still shows when something runs. */
  const layout = () => {
    const rows = {}, heads = [], cue = 30; let y = 70;
    for (const h of TL.halls()) {
      heads.push({ ...h, top: y, h: 26 });
      if (h.closed) for (const s of h.rows) rows[s.id] = { top: y, h: 26, flat: true, hall: h.id };
      y += 26;
      if (!h.closed) for (const s of h.rows) { const flat = TL.closed.has(s.id), size = flat ? 24 : Math.max(SIZE[s.kind], s.id === "main" ? 20 + 62 * Math.max(1, ...strandOf(S.plan, "main").map((e) => e.members?.length ?? 1)) : 0); rows[s.id] = { ...s, top: y, h: size, flat }; y += size; }
    }
    return { rows, heads, cue, total: y };
  };
  let L = null; // set by every view()
  const scroller = () => document.querySelector(".tl-scroll");
  /** Zooms around a time that stays `px` from the left edge. */
  const zoomTo = (z, at, px) => {
    const s = scroller(); px ??= s.clientWidth / 2;
    const t = at ?? DAY0 + (s.scrollLeft + px) / V.z;
    V.z = Math.min(26, Math.max(fit(), z));
    draw();
    s.scrollLeft = x(t) - px;
  };
  const zoom = TL.zoom(".tl-scroll", false, () => V.z, (z, px) => { V.follow = false; zoomTo(z, undefined, px); });
  const timeAt = (ev) => DAY0 + (ev.clientX - document.querySelector(".tl-in").getBoundingClientRect().left) / V.z;
  const rowAt = (ev) => { const y = ev.clientY - document.querySelector(".tl-in").getBoundingClientRect().top; return y >= L.cue && y < L.cue + 40 ? "mark" : strandAt(y); };
  const fit = () => Math.max(0.42, ((scroller()?.clientWidth ?? innerWidth) - 4) / (DAY1 - DAY0));

  const strandAt = (y) => Object.keys(L.rows).find((id) => !L.rows[id].flat && y >= L.rows[id].top && y < L.rows[id].top + L.rows[id].h) ?? L.heads.find((h) => y >= h.top && y < h.top + h.h)?.rows[0]?.id ?? "main";
  const G = { axis: "x", inner: ".tl-in", scroll: ".tl-scroll", z: () => V.z, strandAt };
  const down = (ev, id, kind) => TL.down(ev, G, id, kind);

  const act = (e, s, i, from) => {
    const q = S.T[s.id], c = catOf(e, s), w = (q.end - q.start) * V.z, d = U.drag?.kind === "slot" && U.drag.id === s.id && U.drag.moved ? U.drag : null, low = !!s.cat;
    return html`<div class="act ${q.status} ${s.kind === "break" ? "break" : ""} ${d ? "drag" : ""}" data-d=${c.disc} data-slot=${s.id} title="${s.title}, ${s.riders}\n${clock(q.start)}" style="left:${(q.start - from + (d?.dt ?? 0)) * V.z}px;width:${Math.max(2, w - 1)}px;--k:${((q.actEnd - q.start) / Math.max(0.1, q.end - q.start)) * 100}%"
      @pointerdown=${w > 14 ? (ev) => down(ev, s.id, "slot") : null} @click=${TL.tap(s.id, "slot")}>${w > 14 ? html`<b>${s.kind === "break" ? (w > 50 ? s.title : "") : w > 66 ? html`${s.video ? ico("video") : nothing}${s.title}` : s.video && w > 20 ? ico("video") : i + 1}</b>${w > 150 && !low ? html`<span>${s.riders}</span>` : nothing}${w > 66 && !low ? html`<time>${clock(q.start)}</time>` : nothing}` : nothing}</div>`;
  };
  /** One block. `m` is a category of a double jury: it looks and moves like any other, just next to its partners. */
  const clip = (e, lane, m) => {
    const id = m?.id ?? e.id, c = m ?? e, t = S.T[id], d = [id, e.id].includes(U.drag?.id) && U.drag.kind !== "slot" ? U.drag : null, w = Math.max(3, (t.end - t.start) * V.z - 1);
    const R = L.rows[e.strand];
    if (R.flat) return isEmpty(e) ? nothing : html`<i class="flat ${t.status}" data-d=${discOf(c)} data-id=${id} title="${c.title}\n${clock(t.start)}–${clock(t.end)}" style="left:${x(t.start)}px;width:${w}px;top:${R.top + 7}px"></i>`;
    if (isEmpty(e)) return html`<button class="empty ${e.open ? "open" : ""}" style="left:${x(t.start)}px;top:${R.top + 4}px" data-id=${e.id} title="${e.title}: keine Küren, wird übersprungen" aria-label="${e.title}, leer" @click=${on((ev) => { ev.stopPropagation(); TL.click(ev, e.id); })}>${e.open ? e.title : nothing}</button>`;
    const h = R.h - (e.strand === "main" ? 20 : 10), [n, of] = lane ?? [0, 1];
    const width = d?.value != null ? w + (d.value - (d.kind === "warm" ? e.warm : e.dur)) * V.z : w;
    const bad = !U.ro && S.conflicts.some((x) => x.id === id), slots = m ? e.slots.filter((s) => s.cat === m.id) : e.slots;
    return html`<div class="clip ${e.kind} ${e.type ?? ""} ${t.status} ${U.sel === id ? "sel" : ""} ${TL.pick.has(e.id) ? "pick" : ""} ${d?.moved && d.kind === "move" ? "drag" : ""} ${e.internal ? "internal" : ""} ${bad ? "bad" : ""} ${w < 30 ? "xs" : ""}" data-d=${discOf(c)} data-id=${id} role="button" tabindex="0"
      aria-label="${c.title}, ${clock(t.start)} bis ${clock(t.end)}" title="${c.title}\n${clock(t.start)}–${clock(t.end)}"
      style="left:${x(t.start) + (d?.kind === "move" ? d.dt * V.z : 0)}px;width:${width}px;top:${R.top + 5 + (n * h) / of}px;height:${h / of - (of > 1 ? 3 : 0)}px"
      @pointerdown=${(ev) => down(ev, id, "move")} @click=${TL.tap(id)} @keydown=${on((ev) => { if (ev.key === "Enter") U.sel = id; })}>
      <div class="cap">${w > 30 ? html`${e.fixed != null && !m ? ico("lock") : nothing}${e.internal ? ico("off") : nothing}<b>${w > (m ? 130 : 210) ? c.title : c.short}</b>${w > (m ? 200 : 120) ? html`<time>${clock(t.start)}</time>` : nothing}` : nothing}</div>
      ${e.kind === "block" ? html`<div class="body"><i class="wu-h" style="width:${t.warm * V.z}px"></i>${slots.map((s, i) => act(e, s, i, t.start))}</div>${!locked(e.id) && e.warm && w > 90 && !m ? html`<i class="grip" style="left:${(d?.kind === "warm" ? d.value : e.warm) * V.z - 4}px" title="Einfahrzeit ziehen" @pointerdown=${(ev) => down(ev, e.id, "warm")}></i>` : nothing}`
      : html`${w > 70 && of === 1 ? html`<div class="note">${e.who ? whoText(e) : mins(t.end - t.start)}${e.place ? ` · ${e.place}` : ""}</div>` : nothing}${t.status !== "done" ? html`<i class="grip end" title="Länge ziehen" @pointerdown=${(ev) => down(ev, e.id, "dur")}></i>` : nothing}`}
    </div>`;
  };
  /** The frame that shows which categories take turns. Its bar moves all of them. */
  const frame = (e) => {
    const t = S.T[e.id], R = L.rows.main, d = U.drag?.id === e.id && U.drag.kind === "move" ? U.drag.dt : 0;
    return R.flat ? nothing : html`<div class="linked ${U.sel === e.id ? "sel" : ""} ${!U.ro && S.conflicts.some((c) => c.id === e.id) ? "bad" : ""}" style="left:${x(t.start + d) - 4}px;width:${(t.end - t.start) * V.z + 7}px;top:${R.top - 21}px;height:${R.h + 9}px">
      <button data-id=${e.id} aria-label="Verbundene Kategorien ${e.short}: gemeinsam verschieben oder bearbeiten" title="Laufen im Wechsel. Ziehen verschiebt alle, Klick öffnet die Einstellungen" @pointerdown=${(ev) => down(ev, e.id, "move")} @click=${TL.tap(e.id)}>${ico("link")}${e.fixed != null ? ico("lock") : nothing}</button>
      ${e.slots.filter((s) => s.kind === "break").map((s) => act(e, s, 0, t.start - 2 / V.z))}</div>`;
  };
  /** Bracket over consecutive blocks of one heat, in the head of the main hall. */
  const heats = () => {
    if (L.rows.main.flat) return nothing;
    const runs = [];
    for (const e of strandOf(S.plan, "main")) if (e.heat) {
      const r = runs.at(-1);
      if (r?.name === e.heat && r.last === S.T[e.id].start) (r.end = S.T[e.id].end), (r.last = r.end);
      else runs.push({ name: e.heat, d: e.disc, start: S.T[e.id].start, end: S.T[e.id].end, last: S.T[e.id].end });
    }
    return runs.map((r) => html`<div class="heat" data-d=${r.d} style="left:${x(r.start)}px;width:${(r.end - r.start) * V.z - 2}px;top:${L.rows.main.top - 22}px">${r.name}</div>`);
  };
  const mini = () => {
    const pc = (t) => ((t - DAY0) / (DAY1 - DAY0)) * 100;
    const drag = (ev) => { if (ev.type === "pointermove" && !ev.buttons) return; const r = ev.currentTarget.getBoundingClientRect(), s = scroller(); s.scrollLeft = ((ev.clientX - r.left) / r.width) * s.scrollWidth - s.clientWidth / 2; };
    return html`<div class="mini" @pointerdown=${drag} @pointermove=${drag} aria-hidden="true">
      ${S.plan.entries.filter((e) => !isEmpty(e)).map((e) => html`<i data-d=${discOf(e)} class=${rowOf(e.strand).kind} style="left:${pc(S.T[e.id].start)}%;width:${pc(S.T[e.id].end) - pc(S.T[e.id].start)}%"></i>`)}
      ${S.day === LIVE ? html`<u style="left:${pc(S.now)}%"></u>` : nothing}<span class="win"></span></div>`;
  };
  const stepMin = () => [5, 10, 15, 30, 60, 120].find((m) => m * V.z >= 62);
  /** From the whole event down to single acts. */
  const modes = () => {
    const live = S.day === LIVE, now = V.event ? "event" : V.z >= 12 ? "acts" : V.z >= 4 ? "cats" : "day";
    const go = (k) => { if (k === "event") { V.event = true; draw(); return EV.enter(); } const z = V.z, was = V.event; V.event = false; draw(); if (k === "day") zoomTo(0); else if (k === "cats") zoomTo(6, was || z < 4 ? (live ? S.now + 25 : 660) : undefined); else zoomTo(20, was || z < 12 ? (live ? S.now + 12 : 600) : undefined); };
    return html`<div class="seg">${[["event", "Event"], ["day", "Tag"], ["cats", "Kategorien"], ["acts", "Küren"]].map(([k, n]) => html`<button aria-pressed=${String(now === k)} @click=${() => go(k)}>${n}</button>`)}</div>`;
  };
  EV.toDay = () => { V.event = false; draw(); zoomTo(0); };
  C.schnittplatz = {
    n: 1, name: "Schnittplatz", q: "Can the event be edited like a video project, with halls as tracks and categories as clips?",
    f: [["1A", "Halls with rows. Add rows and whole areas on demand, fold any of them to a thin strip that still shows when something runs"], ["1B", "Double-click anywhere to add an entry or marker right there. A single click never adds anything"], ["1C", "Several rows in one hall: an internal event next to a public one"], ["1D", "Double jury: every category is its own block, side by side like overlapping appointments. Drag one out in front of or behind the frame to take it out; drag the link bar to move all. Shift+click two or more categories to link them"], ["1E", "Warm-ups in a double jury: shared by all, by some, or separate right before a category joins"], ["1F", "Shift plan rows with people; someone planned twice at the same time is flagged"], ["1G", "Ctrl+wheel or pinching with two fingers zooms at that spot; the plain wheel only scrolls, Shift+wheel sideways"], ["1H", "Drag clips to reorder (or place freely), drag acts to change starts, drag edges for lengths"], ["1I", "Zoom levels from the whole event over day and categories to single acts"], ["1J", "“Event” shows all days on one axis with the nights cut out. Drag entries to another day, double-click to add, click a day's name to open it"], ["1K", "“Ganze Veranstaltung” below the plan: categories and finals without a place, and warnings such as a Vorlaufklasse split over two days"], ["1L", "Add a category, a final or a start block without a category (late starters) by double-click; in its editor, pick the acts"], ["1M", "Take a category out of the plan without losing its acts; withdraw a single act and take it back"], ["1N", "“Öffentlich” or “Nur fürs Team”: release start list and timeplan. Try it with 7"]],
    days: true,
    enter() { requestAnimationFrame(() => { if (!scroller()) return; if (V.event) return EV.enter(); V.z = innerWidth < 700 ? 3 : fit(); draw(); if (!scroller()) return; scroller().scrollLeft = x(S.now) - scroller().clientWidth * 0.35; draw(); }); },
    after() {
      if (V.event) return;
      const s = scroller(), w = document.querySelector(".mini .win");
      if (!w) return; // a late scroll event after leaving the page
      if (V.follow && U.playing && !U.drag) s.scrollLeft = x(S.now) - s.clientWidth * 0.35;
      w.style.left = `${(s.scrollLeft / s.scrollWidth) * 100}%`; w.style.width = `${Math.min(100, (s.clientWidth / s.scrollWidth) * 100)}%`;
    },
    view() {
      if (V.event) return EV.view(modes());
      L = layout();
      const T = S.T, total = L.total, ls = Object.fromEntries(S.plan.strands.filter((s) => s.id !== "main").map((s) => [s.id, TL.lanes(strandOf(S.plan, s.id))])), m = stepMin(), live = S.day === LIVE, to = U.drag?.moved && ["move", "slot"].includes(U.drag.kind) ? TL.target(G) : null;
      const list = [...S.plan.entries].sort((a, b) => (a.id < b.id ? -1 : 1));
      return html`${headBar(`Zeitplan · ${dayLong(S.day)}`)}
      <div class="page">
        <div class="tools">${TL.days()}
          ${modes()}
          <span class="row"><button class="btn small" aria-label="Kleiner" title="Kleiner (Strg + Mausrad)" @click=${() => zoomTo(V.z / 1.4)}>${ico("minus")}</button><button class="btn small" aria-label="Größer" title="Größer (Strg + Mausrad)" @click=${() => zoomTo(V.z * 1.4)}>${ico("plus")}</button></span>
          <button class="btn small" aria-pressed=${V.follow} @click=${on(() => { showDay(LIVE); V.follow = !V.follow; scroller().scrollLeft = x(S.now) - scroller().clientWidth * 0.35; })}>${ico("target")}${V.follow ? "Folgt der Uhr" : "Zu jetzt"}</button>
          ${TL.bar()}
          <span class="grow"></span>${legend()}
        </div>
        ${mini()}
        <div class="tl"><div class="tl-names" style="height:${total}px">
          ${L.heads.map((h) => html`<div class="hh" style="top:${h.top}px;height:${h.h}px">${TL.fold(h.id, h.name, h.closed)}<b>${h.name}</b>${h.closed ? nothing : html`<button aria-label="Zeile in ${h.name} anlegen" title="Zeile anlegen" @click=${on((ev) => TL.openRow(ev, { hall: h.id, kind: h.rows.at(-1)?.kind === "main" ? "free" : h.rows.at(-1)?.kind }))}>${ico("plus")}</button>`}</div>
            ${h.closed ? nothing : h.rows.map((s) => html`<div class="hr ${L.rows[s.id].flat ? "flat" : ""}" style="top:${L.rows[s.id].top}px;height:${L.rows[s.id].h}px">${TL.fold(s.id, s.name, L.rows[s.id].flat)}<button class="rn" title="Zeile bearbeiten" @click=${on((ev) => TL.openRow(ev, { ...s }))}>${s.name}</button></div>`)}`)}
          <div class="hh" style="top:${L.cue}px;height:40px"><b style="padding-left:8px">Marker</b></div></div>
        <div class="tl-scroll" @wheel=${zoom.wheel} @touchstart=${zoom.pinch} @scroll=${() => C.schnittplatz.after()}><div class="tl-in" style="width:${x(DAY1)}px;height:${total}px"
            @click=${on((ev) => { if (!ev.target.closest(".clip, .cue, .linked button")) { TL.close(); U.sel = null; if (TL.twice(ev)) TL.insert(ev, rowAt(ev), timeAt(ev)); } })} @dblclick=${on((ev) => { if (!ev.target.closest(".cue")) TL.insert(ev, rowAt(ev), timeAt(ev)); })}>
          ${Array.from({ length: Math.ceil((DAY1 - DAY0) / m) }, (_, i) => html`<div class="tick" style="left:${x(DAY0 + i * m)}px"><time>${clock(DAY0 + i * m)}</time></div>`)}
          ${L.heads.map((h) => html`<div class="band" style="top:${h.top}px;height:${h.h}px"></div>`)}${Object.values(L.rows).filter((r) => r.id).map((r) => html`<div class="sep" style="top:${r.top}px"></div>`)}<div class="sep" style="top:${L.cue}px"></div>
          ${heats()}
          ${list.map((e) => { const b = S.base[e.id]; return b && Math.abs(b.start - T[e.id].start) * V.z > 3 && !isEmpty(e) && T[e.id].status !== "done" && !L.rows[e.strand].flat ? html`<i class="ghost" style="left:${x(b.start)}px;width:${(b.end - b.start) * V.z - 2}px;top:${L.rows[e.strand].top + L.rows[e.strand].h - (e.strand === "main" ? 13 : 5)}px"></i>` : nothing; })}
          <svg class="wires" width=${x(DAY1)} height=${total}>${list.filter((e) => e.anchor && T[e.anchor.to] && !L.rows[e.strand].flat && !L.rows.main.flat).map((e) => { const a = x(T[e.id].end), b = x(T[e.anchor.to].start), y = L.rows[e.strand].top + 14, y2 = L.rows.main.top + L.rows.main.h - 18; return svg`<path d="M${a} ${y} C${a + 14} ${y} ${b} ${y2 + 26} ${b} ${y2}"></path><circle cx=${b} cy=${y2} r="3.500"></circle>`; })}</svg>
          ${list.flatMap((e) => (e.members ? [...e.members.map((m, i) => clip(e, [i, e.members.length], m)), frame(e)] : [clip(e, ls[e.strand]?.[e.id])]))}
          ${S.plan.markers.map((m) => { const d = U.drag?.id === m.id ? U.drag.dt : 0, t = markT(m); return html`<button class="cue ${m.kind} ${t < S.now ? "past" : ""}" data-mark=${m.id} style="left:${x(t + d)}px;top:${L.cue + 6}px" title="${clock(t)} ${m.text}" aria-label="${m.text}, ${clock(t)}" @pointerdown=${(ev) => down(ev, m.id, "mark")} @click=${TL.tap(m.id, "mark")}>${TL.icon(m.kind)}${V.z > 7 || m.kind === "frist" && V.z > 3 ? html`<span>${m.text}</span>` : nothing}</button>${m.kind === "frist" ? html`<i class="frist" style="left:${x(t + d)}px;height:${total}px"></i>` : nothing}`; })}
          ${S.plan.entries.filter((e) => e.fixed != null).map((e) => html`<div class="pin ${T[e.id].late >= 1 ? "late" : ""}" style="left:${x(e.fixed)}px;height:${total - 4}px"><span>${ico("lock")}${clock(e.fixed)}</span></div>`)}
          ${to && !to.stay ? html`<div class="drop" style="left:${x(to.at)}px;top:${L.rows[to.strand ?? "main"].top}px;height:${L.rows[to.strand ?? "main"].h}px"><span>${clock(to.at)}</span></div>` : nothing}
          ${live ? html`<div class="playhead" style="left:${x(S.now)}px;height:${total}px"><span>${clock(Math.floor(S.now))}</span></div>` : nothing}
        </div></div></div>
        ${TL.conflicts((t) => { scroller().scrollLeft = x(t) - 200; })}${TL.picked()}${TL.pop()}${TL.rowPop()}
      </div>`;
    },
  };
}
