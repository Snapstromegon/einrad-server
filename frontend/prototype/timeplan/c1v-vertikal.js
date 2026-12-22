// 1v: the Schnittplatz turned by 90 degrees. Rows are tall enough that every name is always readable.
{
  // Phones get taller rows, because names wrap there.
  const min = () => (innerWidth <= 700 ? 10 : 6), V = { z: innerWidth <= 700 ? 11 : 7 };
  const y = (t) => (t - DAY0) * V.z, box = () => document.querySelector(".vt");
  const phone = () => innerWidth <= 700;
  const colAt = (cross) => { const r = document.querySelector(".vt-body").getBoundingClientRect(); return [...document.querySelectorAll(".vc")].find((c) => { const q = c.getBoundingClientRect(); return cross >= q.left - r.left && cross < q.right - r.left; })?.dataset.col ?? "main"; };
  /** The columns in order: marker, then every hall with its rows. A phone starts with the main row. */
  const cols = () => {
    const lanes = Math.max(1, ...strandOf(S.plan, "main").map((e) => e.members?.length ?? 1));
    const out = TL.halls().flatMap((h) => (h.closed ? [{ id: h.rows[0]?.id, name: h.name, hall: h, flat: true, all: h.rows, w: "112px" }] : h.rows.map((s) => { const flat = TL.closed.has(s.id); return { ...s, row: s, hall: h, flat, all: [s], w: flat ? "38px" : s.id === "main" ? (phone() ? `max(94vw - 62px, ${32 + 138 * lanes}px)` : `minmax(${Math.max(560, 32 + 200 * lanes)}px, 3fr)`) : phone() ? "58vw" : "minmax(170px, 1fr)" }; })));
    out.splice(phone() ? 1 : 0, 0, { id: "mark", name: "Marker", w: phone() ? "42vw" : "160px" });
    return out;
  };
  const G = { axis: "y", inner: ".vt-body", scroll: ".vt", z: () => V.z, strandAt: colAt };
  const down = (id, kind) => (ev) => TL.down(ev, G, id, kind);
  const timeAt = (ev) => DAY0 + (ev.clientY - document.querySelector(".vt-body").getBoundingClientRect().top) / V.z;
  const zoomTo = (z, py) => { const b = box(); py ??= b.clientHeight / 2; const t = (b.scrollTop + py) / V.z; V.z = Math.min(22, Math.max(min(), z)); draw(); b.scrollTop = t * V.z - py; };
  const zoom = TL.zoom(".vt", true, () => V.z, zoomTo);
  const toNow = () => { if (S.day !== LIVE) return void (box().scrollTop = y(Math.min(...S.plan.entries.map((e) => S.T[e.id].start), 600)) - 20); box().scrollTop = y(S.now) - box().clientHeight * 0.25; };
  const act = (e, s, i, cat, from = S.T[e.id].start) => {
    const q = S.T[s.id], c = catOf(e, s), d = U.drag?.id === s.id && U.drag.moved ? U.drag : null, h = (q.end - q.start) * V.z;
    return html`<div class="va ${q.status} ${s.kind === "break" ? "break" : ""} ${s.cat ? "nar" : ""} ${d ? "drag" : ""} ${h > 44 ? "two" : ""}" data-d=${c.disc} data-slot=${s.id} style="top:${(q.start - from + (d?.dt ?? 0)) * V.z}px;height:${h - 1}px;--k:${((q.actEnd - q.start) / Math.max(0.1, q.end - q.start)) * 100}%" @pointerdown=${down(s.id, "slot")} @click=${TL.tap(s.id, "slot")}>
      <time class="num">${clock(q.start)}</time><span class="nm">${cat ? html`<em>${cat}</em>` : nothing}<b>${s.video ? ico("video") : nothing}${s.title}</b> <span>${s.kind === "break" ? `${s.dur} min` : s.riders}${s.club && c.disc !== "g" && h > 44 && !s.cat ? html`<span class="cb"> · ${s.club}</span>` : nothing}</span></span>
      ${s.own ? html`<span class="code" data-d=${s.own.disc}>${s.own.short}</span>` : nothing}${s.kind === "act" && s.people?.some((p) => !p.in) ? html`<span class="fl" title="Nicht eingecheckt">${ico("warn")}</span>` : nothing}${s.kind === "act" && !s.song ? html`<span class="fl" title="Musik fehlt">${ico("music")}</span>` : nothing}</div>`;
  };
  /** Categories of a double jury stand side by side like overlapping appointments, each with its own head. */
  const linked = (e) => {
    const g = S.T[e.id], n = e.members.length, off = (id) => (U.drag?.kind === "move" && [id, e.id].includes(U.drag.id) ? U.drag.dt : 0);
    return html`<div class="linked v ${U.sel === e.id ? "sel" : ""} ${!U.ro && S.conflicts.some((c) => c.id === e.id) ? "bad" : ""}" style="top:${y(g.start + off(e.id)) - 3}px;height:${(g.end - g.start) * V.z + 5}px"><button data-id=${e.id} aria-label="Verbundene Kategorien ${e.short}: gemeinsam verschieben oder bearbeiten" title="Laufen im Wechsel. Ziehen verschiebt alle, Klick öffnet die Einstellungen" @pointerdown=${down(e.id, "move")} @click=${TL.tap(e.id)}>${ico("link")}${e.fixed != null ? ico("lock") : nothing}</button>${e.slots.filter((s) => s.kind === "break").map((s) => act(e, s, 0, null, g.start - 2 / V.z))}</div>
      ${e.members.map((m, i) => { const t = S.T[m.id], w = t.warm * V.z; return html`<div class="vb block lane ${t.status} ${U.sel === m.id ? "sel" : ""} ${TL.pick.has(e.id) ? "pick" : ""} ${off(m.id) ? "drag" : ""}" data-d=${m.disc} data-id=${m.id} style="top:${y(t.start + off(m.id))}px;height:${(t.end - t.start) * V.z - 2}px;left:calc(27px + (100% - 32px) * ${i / n});right:auto;width:calc((100% - 32px) / ${n} - 3px)">
        <div class="vw" style="height:${w}px"></div><div class="vk" role="button" tabindex="0" aria-label="${m.title} bearbeiten" @pointerdown=${down(m.id, "move")} @click=${TL.tap(m.id)} @keydown=${on((ev) => { if (ev.key === "Enter") U.sel = m.id; })}><b>${m.title}</b></div>${w > 44 ? html`<small class="vl">${clock(t.start)} Einfahren, ${mins(t.warm)}</small>` : nothing}
        ${e.slots.filter((s) => s.cat === m.id).map((s, k) => act(e, s, k, null, t.start))}</div>`; })}`;
  };
  const box1 = (e) => {
    const t = S.T[e.id], b = S.base[e.id], d = U.drag?.id === e.id ? U.drag : null, late = b ? t.start - b.start : 0, bad = !U.ro && S.conflicts.some((c) => c.id === e.id);
    const h = (t.end - t.start) * V.z + (d?.value != null ? (d.value - (d.kind === "warm" ? e.warm : e.dur)) * V.z : 0);
    // On a phone the name runs along the strip; a short category shows it above its first act instead.
    const tight = innerWidth <= 700 && h < e.title.length * 8.5 + (e.fixed != null ? 40 : 16);
    const cls = `vb ${e.kind} ${e.type ?? ""} ${t.status} ${U.sel === e.id ? "sel" : ""} ${TL.pick.has(e.id) ? "pick" : ""} ${e.internal ? "internal" : ""} ${bad ? "bad" : ""} ${d?.kind === "move" && d.moved ? "drag" : ""}`;
    const style = `top:${y(t.start + (d?.kind === "move" ? d.dt : 0))}px;height:${Math.max(3, h - 2)}px`;
    if (e.kind === "custom") return h < 4 ? nothing : html`<div class=${cls} data-d=${discOf(e)} data-id=${e.id} style=${style} role="button" tabindex="0" aria-label=${e.title} @pointerdown=${down(e.id, "move")} @click=${TL.tap(e.id)} @keydown=${on((ev) => { if (ev.key === "Enter") U.sel = e.id; })}>
      <span class="cu1 ${h > 44 ? "two" : ""}"><b>${e.fixed != null ? ico("lock") : nothing}${e.internal ? ico("off") : nothing}${e.title}</b><span class="num">${clock(t.start)}–${clock(t.end)}${e.who ? ` · ${whoText(e)}` : ""}${e.place ? ` · ${e.place}` : ""}${e.anchor && entry(e.anchor.to) ? ` · endet ${e.anchor.lead} min vor ${entry(e.anchor.to).short}` : ""}</span></span>${t.status !== "done" ? html`<i class="vg end" @pointerdown=${down(e.id, "dur")}></i>` : nothing}</div>`;
    return html`<div class=${cls} data-d=${discOf(e)} data-id=${e.id} style=${style}>
      <div class="vr" role="button" tabindex="0" aria-label="${e.title} bearbeiten" @pointerdown=${down(e.id, "move")} @click=${TL.tap(e.id)} @keydown=${on((ev) => { if (ev.key === "Enter") U.sel = e.id; })}><b>${e.fixed != null ? ico("lock") : nothing}${tight ? e.short : e.title}</b>${h > 60 ? html`<span class="num">${clock(t.start)}–${clock(t.end)}</span>` : nothing}${h > 90 && Math.abs(late) >= 2 ? html`<span>${signed(late)} min zum Plan</span>` : nothing}</div>
      <div class="vs">${t.warm ? html`<div class="vw" style="height:${(d?.kind === "warm" ? d.value : t.warm) * V.z}px"><span><time class="num">${clock(t.start)}</time> Einfahren, ${mins(t.warm)}</span></div>` : nothing}${e.slots.map((s, i) => act(e, s, i, tight && !i ? e.title : null))}${!locked(e.id) && e.warm ? html`<i class="vg" style="top:${(d?.kind === "warm" ? d.value : e.warm) * V.z - 5}px" title="Einfahrzeit ziehen" @pointerdown=${down(e.id, "warm")}></i>` : nothing}</div></div>`;
  };
  C.vertikal = {
    n: "1v", name: "Schnittplatz vertikal", q: "The same editing with time running down, so every entry and act name is always readable. Also the better fit for a phone.",
    f: [["1vA", "Entry and act names in full at every zoom level; riders too, shortened only in very low rows on a phone"], ["1vB", "Drag an act up or down to change its start, also into another category; drag the coloured side to move the whole category"], ["1vC", "Double jury: the categories stand side by side like overlapping appointments. Drag one out by its head, or move all by the link bar"], ["1vD", "Double-click (or double-tap) anywhere to add an entry or marker right there"], ["1vE", "Rows side by side per hall; add, rename and fold them like in mockup 1"], ["1vF", "Warning signs on acts with a missing rider or missing song"], ["1vG", "Wheel scrolls, Ctrl+wheel or pinching with two fingers zooms"]],
    days: true,
    enter() { requestAnimationFrame(() => { if (box()) draw(); if (box()) toNow(); /* the draw may already show another page */ }); },
    view() {
      const to = U.drag?.moved && ["move", "slot"].includes(U.drag.kind) ? TL.target(G) : null, every = V.z >= 12 ? 5 : 15;
      const cs = cols(), grid = `grid-template-columns:${phone() ? 50 : 56}px ${cs.map((c) => c.w).join(" ")}`;
      const heads = cs.reduce((o, c) => { const l = o.at(-1); if (l && c.hall && l.hall?.id === c.hall.id) l.n++; else o.push({ hall: c.hall, n: 1 }); return o; }, []);
      const col = (c) => {
        if (c.id === "mark") return html`<div class="vm-c" data-col="mark">${S.plan.markers.map((m) => { const t = markT(m) + (U.drag?.id === m.id ? U.drag.dt : 0); return html`<button class="vm ${m.kind} ${t < S.now ? "past" : ""}" data-mark=${m.id} style="top:${y(t)}px" @pointerdown=${down(m.id, "mark")} @click=${TL.tap(m.id, "mark")}>${TL.icon(m.kind)}<span><b class="num">${clock(t)}</b> ${m.text}</span></button>`; })}</div>`;
        const list = c.all.flatMap((s) => strandOf(S.plan, s.id)).filter((e) => !isEmpty(e)), lane = c.id === "main" ? {} : TL.lanes(list);
        if (c.flat) return html`<section class="vc flat" data-col=${c.id}>${list.map((e) => html`<i class="flat ${S.T[e.id].status}" data-d=${discOf(e)} title="${e.title}, ${clock(S.T[e.id].start)}" style="top:${y(S.T[e.id].start)}px;height:${Math.max(3, (S.T[e.id].end - S.T[e.id].start) * V.z - 2)}px"></i>`)}</section>`;
        return html`<section class="vc ${c.id}" data-col=${c.id} style="background-size:100% ${60 * V.z}px">${[...list].sort((a, b) => (a.id < b.id ? -1 : 1)).map((e) => { const [n, of] = lane[e.id] ?? [0, 1]; return e.members ? linked(e) : html`<div class=${of > 1 ? "clash" : ""} style="--l:${(n / of) * 100}%;--r:${100 - ((n + 1) / of) * 100}%">${box1(e)}</div>`; })}${c.id === "main" ? strandOf(S.plan, "main").filter(isEmpty).map((e) => html`<button class="ve" data-id=${e.id} style="top:${y(S.T[e.id].start) - 9}px" @click=${on((ev) => { ev.stopPropagation(); TL.click(ev, e.id); })}>${e.title}: keine Küren</button>`) : nothing}
            ${to && !to.stay && (to.strand ?? "main") === c.id ? html`<div class="vd" style="top:${y(to.at)}px"><span>${clock(to.at)}</span></div>` : nothing}</section>`;
      };
      return html`${headBar(`Zeitplan · ${dayLong(S.day)}`)}
      <div class="page"><div class="tools">${TL.days()}<button class="btn small" @click=${() => { showDay(LIVE); draw(); toNow(); }}>${ico("target")}Zu jetzt</button><span class="row"><button class="btn small" aria-label="Kleiner" title="Kleiner (Strg + Mausrad)" @click=${() => zoomTo(V.z / 1.3)}>${ico("minus")}</button><button class="btn small" aria-label="Größer" title="Größer (Strg + Mausrad)" @click=${() => zoomTo(V.z * 1.3)}>${ico("plus")}</button></span>${TL.bar()}<span class="grow"></span>${legend()}</div>
      <div class="vt" @wheel=${zoom.wheel} @touchstart=${zoom.pinch}><div class="vt-in"><div class="vt-top" style=${grid}>
          <span style="grid-column:1;grid-row:1 / 3"></span>${heads.map((h) => (h.hall ? html`<div class="vh" style="grid-column:span ${h.n};grid-row:1">${TL.fold(h.hall.id, h.hall.name, h.hall.closed)}${h.hall.closed ? nothing : html`<b>${h.hall.name}</b><button aria-label="Zeile in ${h.hall.name} anlegen" title="Zeile anlegen" @click=${on((ev) => TL.openRow(ev, { hall: h.hall.id, kind: h.hall.rows.at(-1).kind === "main" ? "free" : h.hall.rows.at(-1).kind }))}>${ico("plus")}</button>`}</div>` : html`<div class="vh" style="grid-row:1"></div>`))}
          ${cs.map((c, i) => html`<div class="vh2" style="grid-row:2;grid-column:${i + 2}">${c.row ? TL.fold(c.id, c.name, c.flat) : nothing}${c.flat ? (c.row ? nothing : html`<span class="vn">${c.name}</span>`) : c.row ? html`<button class="rn" title="Zeile bearbeiten" @click=${on((ev) => TL.openRow(ev, { ...c.row }))}>${c.name}</button>` : html`<b style="padding:4px 9px">${c.name}</b>`}</div>`)}</div>
        <div class="vt-body" style="height:${y(DAY1)}px;${grid}" @click=${on((ev) => { if (!ev.target.closest(".vb, .vm, .linked button")) { TL.close(); U.sel = null; const c = TL.twice(ev) && ev.target.closest("[data-col]")?.dataset.col; if (c) TL.insert(ev, c, timeAt(ev)); } })} @dblclick=${on((ev) => { if (ev.target.closest(".vm")) return; const c = ev.target.closest("[data-col]")?.dataset.col; if (c) TL.insert(ev, c, timeAt(ev)); })}>
          <div class="gut" data-col="main">${Array.from({ length: Math.ceil((DAY1 - DAY0) / every) }, (_, i) => { const t = DAY0 + i * every; return html`<time class=${t % 60 ? "q" : ""} style="top:${y(t)}px">${clock(t)}</time>`; })}</div>
          ${cs.map(col)}
          ${S.plan.markers.filter((m) => m.kind === "frist").map((m) => html`<i class="vf" style="top:${y(markT(m))}px"></i>`)}
          ${S.day === LIVE ? html`<div class="nowline" style="top:${y(S.now)}px"><span>${clock(Math.floor(S.now))}</span></div>` : nothing}</div></div></div>
      ${TL.conflicts((t) => { box().scrollTop = y(t) - 120; })}${TL.picked()}${TL.pop()}${TL.rowPop()}</div>`;
    },
  };
}
