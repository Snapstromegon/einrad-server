// 12: the whole event, one column per day. Categories move between days; what hangs on them comes along.
{
  const V = { drag: null, over: null };
  const move = (id, from, to, before) => {
    const x = S.plan.pool.find((e) => e.id === id);
    if (x) return TL.plan(x, to, before);
    showDay(from);
    const e = partOf(id), ok = Edit.toDay(id, to, before);
    toast(ok ? (from === to ? `${e.short} neu einsortiert` : `${e.short} läuft jetzt am ${dayName(to)}`) : to < LIVE ? "Der Tag ist vorbei" : "Hier nicht möglich: schon gestartet", ok);
    if (U.sel) showDay(ok ? to : from);
  };
  C.tage = {
    n: 12, name: "Veranstaltungstage", days: true, q: "Can the whole weekend be planned at once: which category runs on which day, and does every day still fit?",
    f: [["12A", "One column per day, with a strip on a shared time scale to compare how full they are"], ["12B", "Drag a category to another day or position. On touch, tap it and pick the day. Its warm-up slots and markers come along"], ["12C", "Per day: start and end, number of acts, room before the hall closes"], ["12D", "Checks across days: a final before its preliminary round, a warm-up tied to a start on another day"], ["12E", "Add days; halls, rows and shift plan rows exist on all of them"], ["12F", "Opens any day in the timeline"], ["12G", "Categories and finals without a place, to drag onto a day, plus warnings for the whole event"], ["12H", "Release of start list and timeplan, or taking it back"]],
    enter() { requestAnimationFrame(() => { const d = document.querySelector(`[data-day="${LIVE}"]`); if (d) d.parentElement.scrollLeft = d.offsetLeft - d.parentElement.offsetLeft; }); },
    view() {
      const pc = (t) => ((t - DAY0) / (DAY1 - DAY0)) * 100, close = S.plan.strands[0].close;
      return html`${headBar("Alle Veranstaltungstage")}<div class="page" style="max-width:1800px"><div class="tools"><span class="muted">Kategorie auf einen anderen Tag ziehen oder antippen</span><span class="grow"></span>${legend(false)}<button class="btn small" @click=${on(() => { Edit.addDay(); toast(`${dayName(S.days.length - 1)} angelegt`, true); })}>${ico("plus")}Tag</button>${TL.release()}</div>
      ${TL.todo((id) => { V.drag = id && { id, day: S.day }; V.over = null; U.drag = id ? { kind: "day" } : null; })}<div class="days2">${S.days.map((d, i) => {
        const p = d.plan, T = i === S.day ? S.T : timesOf(i), main = strandOf(p, "main"), list = main.filter((e) => !isEmpty(e)), acts = list.reduce((n, e) => n + e.slots.filter(isStart).length, 0), end = list.length ? T[list.at(-1).id].end : null, room = end && close - end, bad = conflictsOf(p, T, i), other = p.strands.filter((s) => s.id !== "main").map((s) => [s, strandOf(p, s.id).sort((a, b) => T[a.id].start - T[b.id].start)]).filter(([, l]) => l.length);
        const drop = (before) => ({
          over: (ev) => { if (!V.drag) return; ev.preventDefault(); const k = `${i}:${before}`; if (V.over !== k) { V.over = k; draw(); } },
          drop: on((ev) => { ev.preventDefault(); const g = V.drag; V.drag = V.over = null; U.drag = null; if (g) move(g.id, g.day, i, before); }),
        });
        const last = drop(null);
        return html`<section class="dy ${i === LIVE ? "today" : ""}" data-day=${i}><header><div class="row"><h2 class="grow">${dayName(i)}</h2>${i === LIVE ? html`<span class="chip bad">läuft</span>` : i < LIVE ? html`<span class="chip">vorbei</span>` : nothing}<button class="btn small" @click=${() => { S.day = i; recompute(); location.hash = "schnittplatz"; }}>Im Zeitplan</button></div>
            <p class="small muted">${dateOf(i).toLocaleDateString("de-DE", { day: "numeric", month: "long" })}${list.length ? html`, <b class="num" style="color:var(--ink)">${clock(T[list[0].id].start)}–${clock(end)}</b>, ${acts} Küren` : ", noch leer"}</p>
            <div class="dstrip" aria-hidden="true">${p.entries.filter((e) => !isEmpty(e)).map((e) => html`<i data-d=${discOf(e)} class=${p.strands.find((s) => s.id === e.strand).kind} style="left:${pc(T[e.id].start)}%;width:${pc(T[e.id].end) - pc(T[e.id].start)}%"></i>`)}${i === LIVE ? html`<u style="left:${pc(S.live)}%"></u>` : nothing}</div><div class="dax"><span>8</span><span>12</span><span>16</span><span>20 Uhr</span></div>
            ${list.length ? html`<span class="chip ${room < 0 ? "bad" : room < 30 ? "warn" : "ok"}" style="justify-self:start">${ico(room < 0 ? "warn" : "clock")}${room < 0 ? `${mins(-room)} nach Hallenschluss` : `${mins(room)} Luft bis Hallenschluss`}</span>` : nothing}
            ${bad.filter((c) => c.level === "bad").map((c) => html`<div class="alert bad">${ico("warn")}${c.text}</div>`)}${bad.some((c) => c.level !== "bad") ? html`<details style="border:0;padding:0"><summary class="small">${bad.filter((c) => c.level !== "bad").length} Hinweise</summary>${bad.filter((c) => c.level !== "bad").map((c) => html`<p class="small">${c.text}</p>`)}</details>` : nothing}</header>
          ${list.map((e) => { const h = drop(e.id), fix = d.prog[e.id]?.s != null, row = (c, n) => html`<button class="de ${T[c.id].status} ${V.over === `${i}:${e.id}` && !e.members ? "over" : ""} ${U.sel === c.id ? "sel" : ""}" data-d=${discOf(c)} data-e=${c.id} draggable=${String(!fix)} @dragstart=${(ev) => { V.drag = { id: c.id, day: i }; U.drag = { kind: "day" }; ev.dataTransfer.setData("text/plain", c.id); }} @dragend=${on(() => { V.drag = V.over = null; U.drag = null; })} @dragover=${h.over} @drop=${h.drop} @click=${on(() => { showDay(i); U.sel = c.id; })}><time class="num">${clock(T[c.id].start)}</time><span class="grow"><b>${c.title}</b></span>${e.fixed != null ? ico("lock") : nothing}${e.internal ? ico("off") : nothing}<small class="num">${n ? `${n} Küren, ` : ""}${mins(T[c.id].end - T[c.id].start)}</small></button>`;
            return e.members ? html`<div class="dg ${V.over === `${i}:${e.id}` ? "over" : ""} ${U.sel === e.id ? "sel" : ""}"><button class="dl" data-e=${e.id} aria-label="Verbundene Kategorien ${e.short}: gemeinsam verschieben oder bearbeiten" title="Laufen im Wechsel. Ziehen verschiebt alle" draggable=${String(!fix)} @dragstart=${(ev) => { V.drag = { id: e.id, day: i }; U.drag = { kind: "day" }; ev.dataTransfer.setData("text/plain", e.id); }} @dragend=${on(() => { V.drag = V.over = null; U.drag = null; })} @click=${on(() => { showDay(i); U.sel = e.id; })}>${ico("link")}</button><div class="grow">${e.members.map((m) => row(m, e.slots.filter((s) => s.cat === m.id).length))}</div></div>` : row(e, e.slots.filter(isStart).length); })}
          <div class="dend ${V.over === `${i}:null` ? "over" : ""}" @dragover=${last.over} @drop=${last.drop}>${V.drag ? "Hier ans Ende" : list.length ? "Ende" : "Kategorien hierher ziehen"}</div>
          ${other.length ? html`<details><summary>Parallel dazu (${other.reduce((n, [, l]) => n + l.length, 0)})</summary>${other.map(([s, l]) => html`<p class="small muted" style="margin-top:7px">${rowName(s)}</p>${l.map((e) => html`<button class="de ${T[e.id].status}" data-d=${discOf(e)} @click=${on(() => { showDay(i); U.sel = e.id; })}><time class="num">${clock(T[e.id].start)}</time><span class="grow">${e.title}${e.who ? html`<br><small>${whoText(e)}</small>` : nothing}</span><small>${mins(T[e.id].end - T[e.id].start)}</small></button>`)}`)}</details>` : nothing}</section>`;
      })}</div></div>`;
    },
  };
}
