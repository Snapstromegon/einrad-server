// 6: planning the second hall: who trains when, tied to their start.
{
  const V = { pick: null, tab: "groups", view: "plan", from: 0 };
  const PX = 3, T0 = () => Math.max(DAY0, Math.floor((S.now - 20) / 30) * 30), y = (t) => (t - V.from) * PX;
  /** Keeps the window at the present: old hours scroll off once the clock has moved on. */
  const follow = () => { const f = T0(); if (f !== V.from) { const c = document.querySelector(".eh-cal"), was = c?.scrollTop ?? 0, by = (f - V.from) * PX; V.from = f; if (c) requestAnimationFrame(() => (c.scrollTop = by < 0 ? 0 : Math.max(0, was - by))); } };
  /** Mouse drag of a slot: a coupled one changes its lead and stays coupled, others get a new time. */
  const down = (ev, e) => {
    if (ev.pointerType === "touch" || ev.button) return;
    ev.preventDefault();
    const box = document.querySelector(".eh-in"), y0 = ev.clientY - box.getBoundingClientRect().top, d = (U.drag = { id: e.id, dt: 0, moved: false });
    const move = (m) => { const dy = m.clientY - document.querySelector(".eh-in").getBoundingClientRect().top - y0; d.moved ||= Math.abs(dy) > 4; d.dt = Math.round(dy / PX / 5) * 5; draw(); };
    const up = () => {
      removeEventListener("pointermove", move); removeEventListener("pointerup", up); removeEventListener("pointercancel", up); U.drag = null;
      if (!d.moved) U.sel = e.id;
      else if (locked(e.id)) toast("Läuft schon: nicht verschiebbar");
      else if (d.dt) {
        const at = S.T[e.id].start + d.dt;
        if (at < S.now) toast("Liegt in der Vergangenheit");
        else if (e.anchor && e.anchor.lead - d.dt >= 0) { Edit.set(e.id, { anchor: { to: e.anchor.to, lead: e.anchor.lead - d.dt } }); toast(`Endet jetzt ${e.anchor.lead - d.dt} min vor dem Start`, true); }
        else { Edit.set(e.id, { anchor: undefined, earliest: Math.round(at / 5) * 5 }); toast(`Ab ${clock(Math.round(at / 5) * 5)}${e.anchor ? ", nicht mehr gekoppelt" : ""}`, true); }
      }
      draw();
    };
    addEventListener("pointermove", move); addEventListener("pointerup", up); addEventListener("pointercancel", up);
  };
  /** Everything in the main hall that still has no slot of its own. */
  const open = () => {
    const main = strandOf(S.plan, "main").filter((e) => e.kind === "block" && S.T[e.id].status === "planned" && !isEmpty(e)), has = (id) => S.plan.entries.some((w) => w.strand === "warm" && (w.forAct === id || w.anchor?.to === id));
    return {
      groups: main.filter((e) => e.disc === "g").flatMap((e) => e.slots.filter((s) => isStart(s) && !has(s.id)).map((s) => ({ to: s.id, title: s.club, sub: `${s.title} · ${e.short}`, disc: e.disc, club: s.club, type: "clubwarm", dur: 15 }))),
      cats: main.filter((e) => e.disc !== "g").flatMap((e) => (e.members ?? [e]).filter((c) => !has(c.id)).map((c) => [e, c])).map(([e, c]) => ({ to: c.id, title: `Offenes Einfahren: ${c.short}`, sub: `${e.slots.filter((s) => isStart(s) && (!s.cat || s.cat === c.id)).length} Küren`, disc: e.disc, type: "openwarm", dur: 20 })),
    };
  };
  /** Free places in front of the start, the best first. */
  const places = (it, plan = S.plan, T = S.T) => {
    const start = T[it.to].start, warm = strandOf(plan, "warm"), out = [];
    for (let lead = 5; lead <= 100; lead += 5) {
      const b = start - lead, a = b - it.dur;
      if (a < S.now) break;
      if (warm.some((e) => T[e.id].start < b - 0.5 && T[e.id].end > a + 0.5)) continue;
      if (it.club && plan.entries.some((e) => e.slots.some((s) => s.club === it.club && T[s.id].start < b && T[s.id].end > a))) continue;
      out.push({ lead, a, b });
    }
    // Only places that do not overlap each other, so what is counted is what is shown.
    return out.sort((p, q) => Math.abs(p.lead - 20) - Math.abs(q.lead - 20)).filter(function (p) { return this.every((q) => Math.abs(q.a - p.a) >= it.dur) && this.push(p); }, []);
  };
  const make = (it, lead) => ({ type: it.type, title: it.title, short: it.title, dur: it.dur, disc: it.disc, club: it.club, forAct: it.club ? it.to : undefined, anchor: { to: it.to, lead } });
  const auto = () => {
    let n = 0, miss = 0;
    edit("Automatisch verteilt", (p) => { for (const it of open().groups) { const T = compute(p, S.prog, S.now, S.base), pl = places(it, p, T)[0]; if (!pl) { miss++; continue; } p.entries.push({ id: `n${++newId}`, kind: "custom", slots: [], strand: "warm", ...make(it, pl.lead) }); n++; } return n > 0; });
    toast(n ? `${n} Slots verteilt${miss ? `, ${miss} ohne freien Platz` : ""}` : "Nichts zu verteilen", n > 0);
  };
  const clubs = () => CLUBS.map((c) => {
    const rows = [...S.plan.entries.filter((e) => e.club === c && e.strand === "warm").map((e) => ({ t: S.T[e.id].start, e2: S.T[e.id].end, k: "warm", n: `Einfahren bis ${clock(S.T[e.id].end)}, Einfahrhalle`, d: e.disc })), ...strandOf(S.plan, "main").flatMap((e) => e.slots.filter((s) => s.club === c).map((s) => ({ t: S.T[s.id].start, e2: S.T[s.id].end, k: "act", n: s.title, r: s.riders, d: e.disc, code: e.short })))].filter((r) => r.e2 > S.now).sort((a, b) => a.t - b.t);
    return { c, rows };
  });
  C.einfahrhalle = {
    n: 6, name: "Einfahrhallen-Planer", q: "Can open warm-ups and club slots be planned in seconds, and move by themselves when the main hall runs late?",
    f: [["6A", "To-do list of groups and categories without a slot"], ["6B", "Pick one and only the places that fit light up, best one first"], ["6C", "Slots are tied to a start (ends 20 min before) and drift with the delay"], ["6D", "Fill all group slots automatically, with undo"], ["6E", "Double bookings and a club riding during its own slot are flagged"], ["6G", "Drag a slot with the mouse; a coupled one stays coupled and changes its lead"], ["6F", "Club sheet: one card per club with slots and starts, ready to hand out"]],
    enter() { V.pick = null; V.from = T0(); },
    view() {
      if (!V.from) V.from = T0(); else if (!U.drag) follow();
      const o = open(), items = o[V.tab], pick = V.pick && [...o.groups, ...o.cats].find((i) => i.to === V.pick), pl = pick ? places(pick) : [], H = (1200 - V.from) * PX, wc = S.conflicts.filter((c) => entry(c.id)?.strand === "warm");
      const show = (e) => S.T[e.id].end > V.from && !isEmpty(e) && S.T[e.id].end - S.T[e.id].start > 0.5;
      const warm = strandOf(S.plan, "warm").filter(show).sort((a, b) => S.T[a.id].start - S.T[b.id].start);
      const lane = {}; warm.forEach((e, i) => { const p = warm[i - 1]; if (p && S.T[p.id].end > S.T[e.id].start + 0.5) { lane[p.id] ??= 0; lane[e.id] = 1 - lane[p.id]; } });
      return html`${headBar("Einfahrhalle planen")}
      <div class="page"><div class="tools">${seg([["plan", "Hallenplan"], ["clubs", "Vereinszettel"]], V.view, (v) => (V.view = v))}<button class="btn small" @click=${on(auto)}>${ico("grid")}Gruppen automatisch verteilen</button><span class="grow"></span>${legend(false)}</div>
      ${wc.map((c) => html`<button class="alert ${c.level}" style="margin-bottom:8px" @click=${on(() => (U.sel = c.id))}>${ico("warn")}${c.text}</button>`)}
      ${V.view === "clubs" ? html`<div class="clubs">${clubs().map(({ c, rows }) => html`<section class="panel"><h2>${c}</h2>${rows.length ? rows.map((r) => html`<div class="cl ${r.k === "warm" ? "cl-warm" : ""}" data-d=${r.d}><time class="num">${clock(r.t)}</time><i></i><span class="grow"><b>${r.n}</b><small>${r.r ?? "Eigener Slot"}${r.code ? ` · ${r.code}` : ""}</small></span></div>`) : html`<p class="muted">Heute keine weiteren Termine</p>`}</section>`)}</div>`
      : html`<div class="eh"><section class="panel tray"><h2>Noch ohne Slot</h2><div style="margin:8px 0">${seg([["groups", `Gruppen (${o.groups.length})`], ["cats", `Kategorien (${o.cats.length})`]], V.tab, (v) => { V.tab = v; V.pick = null; })}</div>
          ${items.map((i) => html`<button class="ti ${V.pick === i.to ? "on" : ""}" data-d=${i.disc} @click=${on(() => { V.pick = V.pick === i.to ? null : i.to; const p = places(i)[0]; if (V.pick && p) requestAnimationFrame(() => { const b = document.querySelector(".eh-cal"); b.scrollTop = y(p.a) - 120; }); })}><b>${i.title}</b><small>${i.sub}</small><small>Start ${clock(S.T[i.to].start)}, ${i.dur} min Slot</small></button>`)}
          ${items.length ? nothing : html`<p class="chip ok">${ico("check")}Alle haben einen Slot</p>`}</section>
        <section class="eh-r"><p class="say">${pick ? pl.length ? html`${ico("target")}<span>${pl.length === 1 ? "Ein Platz passt" : `${pl.length} Plätze passen`} für <b>${pick.title}</b>. Antippen zum Buchen.</span>` : html`${ico("warn")}<span>Kein freier Platz in den 100 min vor dem Start von <b>${pick.title}</b>. Verschiebe einen anderen Slot.</span>` : html`${ico("info")}<span>Links etwas auswählen, dann leuchten die passenden Plätze auf. Einen Slot antippen, um ihn zu ändern.</span>`}</p>
          <div class="eh-cal"><div class="eh-h"><span></span><b>Einfahrhalle</b><b>Haupthalle</b></div><div class="eh-in" style="height:${H}px">
            <div class="gut">${Array.from({ length: Math.ceil((1200 - V.from) / 15) }, (_, i) => V.from + i * 15).map((t) => html`<time class=${t % 60 ? "q" : ""} style="top:${y(t)}px">${clock(t)}</time>`)}</div>
            <div class="eh-c w">${warm.map((e) => { const t = S.T[e.id], h = (t.end - t.start) * PX, to = e.anchor && (entry(e.anchor.to) ?? slotOf(e.anchor.to)[0]); return html`<button class="sw ${e.type} ${t.status} ${wc.some((c) => c.id === e.id) ? "bad" : ""}" data-d=${discOf(e)} style="top:${y(t.start + (U.drag?.id === e.id ? U.drag.dt : 0))}px;height:${h - 2}px;${e.id in lane ? `width:49%;left:${lane[e.id] * 50}%` : ""}" @pointerdown=${(ev) => down(ev, e)} @click=${on((ev) => { if (ev.pointerType === "touch" || ev.detail === 0) U.sel = e.id; })}><b>${e.title}</b>${h > 40 ? html`<small>${clock(t.start)}–${clock(t.end)}${to ? html` ${ico("link")}${e.anchor.lead} min vor ${to.short}` : ""}</small>` : nothing}</button>`; })}
              ${pick ? pl.map((p, i) => html`<button class="fit ${i ? "" : "best"}" style="top:${y(p.a)}px;height:${pick.dur * PX - 2}px" @click=${on(() => { Edit.addTo("warm", make(pick, p.lead)); toast(`${pick.title}: ${clock(p.a)} gebucht`, true); V.pick = null; })}><b>${clock(p.a)}–${clock(p.b)}</b><span>${i ? "" : "Beste: "}${p.lead} min vorher</span></button>`) : nothing}</div>
            <div class="eh-c m">${strandOf(S.plan, "main").filter(show).map((e) => { const t = S.T[e.id], h = (t.end - t.start) * PX, hit = pick && (pick.to === e.id || e.slots.some((s) => s.id === pick.to)); return html`<div class="sm ${hit ? "hit" : ""}" data-d=${discOf(e)} style="top:${y(t.start)}px;height:${h - 2}px">${h > 19 ? html`<b>${e.short}</b>` : nothing}${hit && e.id !== pick.to ? html`<i style="top:${(S.T[pick.to].start - t.start) * PX}px;height:${(S.T[pick.to].end - S.T[pick.to].start) * PX}px"></i>` : nothing}</div>`; })}</div>
            ${S.now > V.from ? html`<div class="nowline" style="top:${y(S.now)}px"><span>${clock(Math.floor(S.now))}</span></div>` : nothing}</div></div></section></div>`}</div>`;
    },
  };
}
