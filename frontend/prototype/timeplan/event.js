let EV;
// The "Event" zoom level of mockup 1: every day on one time axis. Nights are cut out; rows are the same as in the day timeline.
{
  const V = { z: 0.6, min: 0 };
  const GAP = 14, HEAD = 58, CUE = 34, k = Math.min(1.7, Math.max(1, (innerHeight - 330) / 360)), SIZE = { main: 110 * k, warm: 58 * k, free: 46 * k, shift: 46 }; // taller rows on tall screens
  let L = null; // set by every view(): {days, rows, heads, total, width}
  const el = (q) => document.querySelector(q);
  const layout = () => {
    let left = 0;
    const days = S.days.map((d, i) => {
      const T = i === S.day ? S.T : timesOf(i), all = d.plan.entries.filter((e) => !isEmpty(e)).map((e) => T[e.id]);
      const from = all.length ? Math.max(DAY0, Math.floor((Math.min(...all.map((t) => t.start)) - 20) / 60) * 60) : 540, to = all.length ? Math.min(DAY1, Math.ceil((Math.max(...all.map((t) => t.end)) + 20) / 60) * 60) : 1080;
      const day = { i, plan: d.plan, prog: d.prog, T, from, to, left, bad: U.ro ? [] : conflictsOf(d.plan, T, i) };
      left += (to - from) * V.z + GAP;
      return day;
    });
    const rows = {}, heads = []; let y = HEAD + CUE;
    for (const h of TL.halls()) {
      heads.push({ ...h, top: y });
      if (h.closed) for (const s of h.rows) rows[s.id] = { top: y, h: 26, flat: true };
      y += 26;
      if (!h.closed) for (const s of h.rows) { const flat = TL.closed.has(s.id), size = flat ? 24 : s.id === "main" ? Math.max(SIZE.main, 14 + 42 * k * Math.max(...S.days.flatMap((d) => strandOf(d.plan, "main").map((e) => e.members?.length ?? 1)))) : SIZE[s.kind]; rows[s.id] = { top: y, h: size, flat }; y += size; }
    }
    return { days, rows, heads, total: y, width: left - GAP };
  };
  const X = (d, t) => d.left + (t - d.from) * V.z;
  const at = (px) => { const d = L.days.findLast((q) => px >= q.left) ?? L.days[0]; return { d, t: Math.max(d.from, Math.min(d.to, d.from + (px - d.left) / V.z)) }; };
  const pos = (ev) => { const r = el(".gp .tl-in").getBoundingClientRect(); return [ev.clientX - r.left, ev.clientY - r.top]; };
  const rowAt = (y) => (y < HEAD + CUE ? "mark" : Object.keys(L.rows).find((id) => y >= L.rows[id].top && y < L.rows[id].top + L.rows[id].h));
  const fit = () => { const mins2 = L.days.reduce((n, d) => n + d.to - d.from, 0); return Math.max(0.28, (el(".gp .tl-scroll").clientWidth - GAP * L.days.length) / mins2); };
  /** Zooms around the time that is `px` from the left edge. */
  const zoom = (z, px) => {
    const s = el(".gp .tl-scroll"); px ??= s.clientWidth / 2;
    const { d, t } = at(s.scrollLeft + px);
    V.z = Math.min(14, Math.max(fit(), z)); draw();
    s.scrollLeft = X(L.days[d.i], t) - px;
  };
  const hands = TL.zoom(".gp .tl-scroll", false, () => V.z, zoom);
  const open = (d, id) => { TL.close(); showDay(d.i); U.sel = id; };
  /** Where a dragged entry would land: {d, t, before}. */
  const target = () => {
    const g = U.drag, from = L.days[g.day], e = entryIn(from, g.id), t0 = from.T[g.id], left = X(from, t0.start) + g.dx, { d, t } = at(left + 1), main = e.strand === "main", half = (t0.end - t0.start) / 2;
    if (!main) return { d, t: Math.round(t / 5) * 5, row: e.strand };
    const next = strandOf(d.plan, "main").find((x) => x.id !== e.id && !isEmpty(x) && d.prog[x.id]?.s == null && (d.T[x.id].start + d.T[x.id].end) / 2 > t + half);
    return { d, t: next ? d.T[next.id].start : d.T[strandOf(d.plan, "main").findLast((x) => !isEmpty(x))?.id]?.end ?? d.from, start: t, before: next?.id ?? null, row: "main" };
  };
  const entryIn = (d, id) => d.plan.entries.find((e) => e.id === id || e.members?.some((m) => m.id === id));
  /** Mouse drag, also onto another day. Touch opens the editor, which has the day and order. */
  const down = (ev, day, id) => {
    if (U.ro || ev.pointerType === "touch" || ev.button) return;
    ev.preventDefault(); ev.stopPropagation();
    const [p0] = pos(ev), g = (U.drag = { kind: "event", id, day: day.i, dx: 0, moved: false }), s = el(".gp .tl-scroll");
    let last = ev;
    const move = (m) => { last = m; g.dx = pos(m)[0] - p0; g.moved ||= Math.abs(g.dx) > 4; draw(); };
    const timer = setInterval(() => { const r = s.getBoundingClientRect(), a = last.clientX - r.left, by = a < 40 ? -14 : a > r.width - 40 ? 14 : 0; if (by && g.moved) { s.scrollLeft += by; move(last); } }, 30);
    const up = () => {
      clearInterval(timer); removeEventListener("pointermove", move); removeEventListener("pointerup", up); removeEventListener("pointercancel", up);
      const to = g.moved && target(), from = L.days[g.day], e = entryIn(from, id), part = e.members?.find((m) => m.id === id) ?? e; U.drag = null;
      const eat = (c) => c.stopPropagation(); addEventListener("click", eat, { capture: true, once: true }); setTimeout(() => removeEventListener("click", eat, true));
      if (!to) open(from, id);
      else if (from.prog[e.id]?.s != null) toast("Läuft schon oder ist vorbei: nicht verschiebbar");
      else if (to.d.i < LIVE) toast("Der Tag ist vorbei");
      else if (to.d.i === from.i) {
        const t = from.T[e.id], mid = to.start + (from.T[id].end - from.T[id].start) / 2;
        showDay(from.i);
        if (part !== e && mid > t.start && mid < t.end) toast("Bleibt in der Doppeljury. Zum Herausnehmen davor oder dahinter ziehen");
        else { Edit.placeAt(id, to.row, to.start ?? notPast(to.t), to.row !== "main" || e.fixed != null); toast(`${part.short} startet jetzt um ${clock(S.T[id].start)}`, true); }
      } else { showDay(from.i); const ok = Edit.toDay(id, to.d.i, to.before, to.row === "main" ? undefined : to.t); showDay(ok ? to.d.i : from.i); toast(ok ? `${part.short} läuft jetzt am ${dayName(to.d.i)} um ${clock(S.T[id].start)}` : "Hier nicht möglich", ok); }
      draw();
    };
    addEventListener("pointermove", move); addEventListener("pointerup", up); addEventListener("pointercancel", up);
  };
  const tap = (d, id) => on((ev) => { ev.stopPropagation(); if (U.ro || ev.pointerType === "touch" || ev.detail === 0) open(d, id); });
  const clip = (d, e, [n, of], m) => {
    const c = m ?? e, t = d.T[c.id], R = L.rows[e.strand], w = Math.max(3, (t.end - t.start) * V.z - 1), g = U.drag?.moved && [c.id, e.id].includes(U.drag.id) && U.drag.day === d.i ? U.drag : null, left = X(d, t.start) + (g?.dx ?? 0);
    if (isEmpty(e)) return nothing;
    if (R.flat) return html`<i class="flat ${t.status}" data-d=${discOf(c)} style="left:${left}px;width:${w}px;top:${R.top + 7}px" title="${c.title}, ${clock(t.start)}–${clock(t.end)}"></i>`;
    const h = R.h - (e.strand === "main" ? 14 : 8), slots = m ? e.slots.filter((s) => s.cat === m.id) : e.slots, thin = h / of < 40;
    return html`<div class="clip ${e.kind} ${e.type ?? ""} ${t.status} ${U.sel === c.id && S.day === d.i ? "sel" : ""} ${g ? "drag" : ""} ${e.internal ? "internal" : ""} ${d.bad.some((q) => q.id === c.id) ? "bad" : ""} ${w < 30 ? "xs" : ""}" data-d=${discOf(c)} data-id=${c.id} role="button" tabindex="0" aria-label="${dayName(d.i)}, ${c.title}, ${clock(t.start)} bis ${clock(t.end)}" title="${c.title}\n${clock(t.start)}–${clock(t.end)}"
      style="left:${left}px;width:${w}px;top:${R.top + 4 + (n * h) / of}px;height:${h / of - (of > 1 ? 3 : 0)}px" @pointerdown=${(ev) => down(ev, d, c.id)} @click=${tap(d, c.id)} @keydown=${on((ev) => { if (ev.key === "Enter") open(d, c.id); })}>
      <div class="cap">${w > 30 ? html`${e.fixed != null && !m ? ico("lock") : nothing}${e.internal && w > 70 ? ico("off") : nothing}<b>${w > 210 ? c.title : c.short}</b>${w > 120 ? html`<time>${clock(t.start)}</time>` : nothing}` : nothing}</div>
      ${e.kind === "block" ? html`<div class="body"><i class="wu-h" style="width:${t.warm * V.z}px"></i>${slots.map((s, i) => { const q = d.T[s.id], sw = (q.end - q.start) * V.z; return html`<div class="act ${q.status} ${s.kind === "break" ? "break" : ""}" data-d=${catOf(e, s).disc} title="${s.title}, ${s.riders ?? ""}\n${clock(q.start)}" style="left:${(q.start - t.start) * V.z}px;width:${Math.max(1, sw - 1)}px;--k:${((q.actEnd - q.start) / Math.max(0.1, q.end - q.start)) * 100}%">${sw > 66 && !thin ? html`<b>${s.title}</b>` : sw > 16 && !thin ? html`<b>${i + 1}</b>` : nothing}</div>`; })}</div>` : w > 80 && of === 1 && !thin ? html`<div class="note">${e.who ? whoText(e) : mins(t.end - t.start)}</div>` : nothing}</div>`;
  };
  const step = () => [15, 30, 60, 120, 240].find((m) => m * V.z >= 52) ?? 240;
  EV = {
    /** Opens one day in the day timeline; set by mockup 1. */
    toDay: null,
    enter() { V.z = fit(); draw(); el(".gp .tl-scroll").scrollLeft = L.days[LIVE].left; },
    view(modes) {
      L = layout();
      const to = U.drag?.kind === "event" && U.drag.moved ? target() : null, m = step(), all = L.days.reduce((n, d) => n + strandOf(d.plan, "main").reduce((k, e) => k + e.slots.filter(isStart).length, 0), 0);
      return html`${headBar(`Zeitplan · ${S.days.length} Tage, ${all} Küren`)}<div class="page gp"><div class="tools">${TL.days(() => EV.toDay(S.day))}${modes}
          <span class="row"><button class="btn small" aria-label="Kleiner" title="Kleiner (Strg + Mausrad)" @click=${() => zoom(V.z / 1.4)}>${ico("minus")}</button><button class="btn small" aria-label="Größer" title="Größer (Strg + Mausrad)" @click=${() => zoom(V.z * 1.4)}>${ico("plus")}</button></span>${U.ro ? nothing : html`<button class="btn small" @click=${on(() => { Edit.addDay(); toast(`${dayName(S.days.length - 1)} angelegt`, true); })}>${ico("plus")}Tag anlegen</button>${TL.release()}`}<span class="grow"></span>${legend()}</div>
        <div class="tl"><div class="tl-names" style="height:${L.total}px"><div class="hh" style="top:${HEAD}px;height:${CUE}px"><b style="padding-left:8px">Marker</b></div>${L.heads.map((h) => html`<div class="hh" style="top:${h.top}px;height:26px">${TL.fold(h.id, h.name, h.closed)}<b>${h.name}</b></div>${h.closed ? nothing : h.rows.map((s) => html`<div class="hr ${L.rows[s.id].flat ? "flat" : ""}" style="top:${L.rows[s.id].top}px;height:${L.rows[s.id].h}px">${TL.fold(s.id, s.name, L.rows[s.id].flat)}<button class="rn" title="Zeile bearbeiten" @click=${on((ev) => TL.openRow(ev, { ...s }))}>${s.name}</button></div>`)}`)}</div>
          <div class="tl-scroll" @wheel=${hands.wheel} @touchstart=${hands.pinch}><div class="tl-in" style="width:${L.width}px;height:${L.total}px" @click=${on((ev) => { if (ev.target.closest(".clip, .cue, .linked button, .gd-h")) return; TL.close(); U.sel = null; if (TL.twice(ev)) add(ev); })} @dblclick=${on((ev) => { if (!ev.target.closest(".clip, .cue, .gd-h")) add(ev); })}>
            ${L.heads.map((h) => html`<div class="band" style="top:${h.top}px;height:26px"></div>`)}${Object.values(L.rows).map((r) => html`<div class="sep" style="top:${r.top}px"></div>`)}<div class="sep" style="top:${HEAD}px"></div>
            ${L.days.map((d) => {
              const w = (d.to - d.from) * V.z, main = strandOf(d.plan, "main").filter((e) => !isEmpty(e)), acts = main.reduce((n, e) => n + e.slots.filter(isStart).length, 0), bad = d.bad.length, rowsOf = d.plan.strands.map((s) => [s, TL.lanes(strandOf(d.plan, s.id), d.T)]);
              return html`${Array.from({ length: Math.ceil((d.to - d.from) / m) }, (_, i) => d.from + i * m).map((t) => html`<div class="tick" style="left:${X(d, t)}px;top:${HEAD - 20}px"><time>${m < 60 || V.z * 60 > 46 ? clock(t) : Math.floor(t / 60)}</time></div>`)}
                <button class="gd-h ${d.i === LIVE ? "today" : ""}" style="left:${d.left}px;width:${w}px" @click=${on(() => { showDay(d.i); EV.toDay(d.i); })} title="Diesen Tag öffnen"><b>${w > 330 ? dayLong(d.i).replace(/ \d{4}$/, "") : dayName(d.i)}</b>${w > 230 ? html`<small class="num">${main.length ? `${clock(d.T[main[0].id].start)}–${clock(d.T[main.at(-1).id].end)}, ${acts} Küren` : "noch leer"}</small>` : nothing}${bad ? html`<span class="chip ${d.bad.some((q) => q.level === "bad") ? "bad" : "warn"}" title=${d.bad.map((q) => q.text).join("\n")}>${ico("warn")}${bad}</span>` : nothing}</button>
                ${d.i ? html`<div class="night" style="left:${d.left - GAP}px;width:${GAP}px;height:${L.total}px"></div>` : nothing}
                ${rowsOf.flatMap(([, ls]) => Object.keys(ls).map((id) => d.plan.entries.find((e) => e.id === id)).flatMap((e) => (e.members ? [...e.members.map((c, i) => clip(d, e, [i, e.members.length], c)), L.rows.main.flat ? nothing : html`<div class="linked" style="left:${X(d, d.T[e.id].start) - 3}px;width:${(d.T[e.id].end - d.T[e.id].start) * V.z + 5}px;top:${L.rows.main.top - 19}px;height:${L.rows.main.h + 12}px"><button aria-label="Verbundene Kategorien ${e.short}: gemeinsam verschieben oder bearbeiten" title="Laufen im Wechsel" @pointerdown=${(ev) => down(ev, d, e.id)} @click=${tap(d, e.id)}>${ico("link")}</button></div>`] : [clip(d, e, ls[e.id])])))}
                ${d.plan.markers.map((k) => { const t = k.to && d.T[k.to] ? d.T[k.to].start + k.off : k.t; return t < d.from || t > d.to ? nothing : html`<button class="cue ${k.kind} ${V.z < 1.7 ? "dot" : ""} ${d.i < LIVE || (d.i === LIVE && t < S.live) ? "past" : ""}" style="left:${X(d, t)}px;top:${HEAD + 3}px" title="${clock(t)} ${k.text}" aria-label="${k.text}, ${clock(t)}" @click=${on((ev) => { ev.stopPropagation(); showDay(d.i); TL.click(ev, k.id, "mark"); })}>${TL.icon(k.kind)}</button>`; })}
                ${d.plan.entries.filter((e) => e.fixed != null).map((e) => html`<div class="pin" style="left:${X(d, e.fixed)}px;top:${HEAD}px;height:${L.total - HEAD}px" title="Fix um ${clock(e.fixed)}"></div>`)}
                ${d.i === LIVE ? html`<div class="playhead" style="left:${X(d, S.live)}px;top:${HEAD - 22}px;height:${L.total - HEAD + 22}px"><span>${clock(Math.floor(S.live))}</span></div>` : nothing}`; })}
            ${to ? html`<div class="drop" style="left:${X(to.d, to.t)}px;top:${L.rows[to.row].top}px;height:${L.rows[to.row].h}px"><span>${dayName(to.d.i).slice(0, 2)} ${clock(to.t)}</span></div>` : nothing}
          </div></div></div>
        ${L.days.map((d) => (d.bad.length ? html`<details class="gpc"><summary>${dayName(d.i)}: ${d.bad.length} ${d.bad.length === 1 ? "Hinweis" : "Hinweise"}</summary>${d.bad.map((q) => html`<div class="alert ${q.level === "bad" ? "bad" : ""}">${ico("warn")}<span class="grow">${q.text}</span><button class="btn small" @click=${on(() => open(d, q.id))}>Öffnen</button></div>`)}</details>` : nothing))}${U.ro ? nothing : TL.todo()}${TL.pop()}${TL.rowPop()}</div>`;
    },
  };
  const add = (ev) => { const [px, y] = pos(ev), row = rowAt(y), { d, t } = at(px); if (!row) return; showDay(d.i); TL.insert(ev, row, t); };
}
