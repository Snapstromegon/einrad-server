// 10: the jury lead's screen: who sits where, what is wrong, how fast judging goes.
{
  const W = {}, V = { me: ["jury", "orga"], seat: null };
  /** How long judging really took per act: until the next act of the same table could start. */
  const pace = () => {
    const out = [];
    for (const e of strandOf(S.plan, "main")) if (e.kind === "block" && !e.overlap) e.slots.forEach((s, i) => {
      const end = S.prog[s.id]?.e, n = e.slots[i + 1], c = catOf(e, s);
      if (!isStart(s) || end == null || !n || !isStart(n)) return;
      const till = S.prog[n.id]?.s;
      out.push({ s, e, jury: juryOf(e, s), plan: c.judge, need: (M.ready[n.id] ?? till ?? S.now) - end, run: till == null && M.ready[n.id] == null });
    });
    return out;
  };
  /** Stretches at the table without a break of more than 5 minutes, per jury. */
  const loads = () => [1, 2].flatMap((j) => {
    const out = [];
    for (const e of strandOf(S.plan, "main")) if (!isEmpty(e) && juriesOf(e).includes(j)) { const t = S.T[e.id], l = out.at(-1); if (l && t.start - l.end <= 5) (l.end = t.end), l.es.push(e); else out.push({ j, start: t.start, end: t.end, es: [e] }); }
    return out;
  }).sort((a, b) => a.start - b.start);
  C.juryleitung = {
    n: 10, name: "Juryleitung", q: "Can the head judge see seats, problems and judging pace next to the running act, and react without leaving the screen?",
    f: [["10A", "One screen on 16:9 and iPad Air: running act, both jury tables, speed, warnings and messages"], ["10B", "Seats one per line; tap one for a popup: missing, reserve steps in, have them called out"], ["10C", "Double jury: seat numbers continue (T6), each act shows its table"], ["10D", "Warnings: empty seat, judge linked to a rider, too long without a break, late fixed points"], ["10E", "Judging speed per act against the plan, the running one live"], ["10F", "Load per jury over the day in a popup"], ["10G", "Same message stream as moderation, for the roles of the jury lead"], ["10H", "Mark each jury as judging or ready. Moderation and music see it at once; it resets when the act starts"]],
    view() {
      const c = current(), run = c && juriesOf(c.e).length ? c.e : null, nextJ = strandOf(S.plan, "main").find((e) => S.T[e.id].status === "planned" && !isEmpty(e) && juriesOf(e).length), on2 = run ?? nextJ, double = !!on2?.members, now = juriesOf(on2 ?? {}), ld = loads(), pc = pace().slice(-10), done = pc.filter((x) => !x.run), avg = done.length ? done.reduce((m, x) => m + x.need - x.plan, 0) / done.length : 0;
      const warns = [];
      for (const g of gaps().filter((x) => x.role === "jury")) warns.push({ bad: now.includes(+g.key[5]), text: `Jury ${g.key[5]}, ${g.key.slice(6)}: ${g.sub}`, g });
      for (const [j, { seats }] of Object.entries(M.seats)) for (const q of seats) if (q.rel) { const [e, s] = slotOf(q.rel); if (e && S.T[s.id].status !== "done" && juryOf(e, s) === +j) warns.push({ text: `${q.n} (Jury ${j}, ${q.k}) gehört zu ${s.riders}, startet ${clock(S.T[s.id].start)} in ${catOf(e, s).short}` }); }
      for (const l of ld) if (l.end > S.now && l.end - l.start > 120) warns.push({ text: `Jury ${l.j} sitzt ${clock(l.start)}–${clock(l.end)} ohne Pause: ${mins(l.end - l.start)}` });
      for (const x of S.conflicts) if (x.level === "bad") warns.push({ bad: true, text: x.text });
      const call = (g) => { send({ from: "jury", to: ["mod"], text: g.text, prio: "now", key: g.key }); toast("Geht an die Moderation"); };
      const offs = (j) => (double && j === 2 ? { T: 5, P: 5, A: 3 } : { T: 0, P: 0, A: 0 }), num = (j, k) => `${k[0]}${+k.slice(1) + offs(j)[k[0]]}`;
      const table = (j) => {
        const { seats, reserve } = M.seats[j], es = double ? on2.members.filter((m) => on2.slots.some((s) => s.cat === m.id && s.table === j - 1)) : now.includes(j) ? [on2] : [], first = strandOf(S.plan, "main").find((e) => S.T[e.id].status === "planned" && !isEmpty(e) && juriesOf(e).includes(j));
        return html`<div class="tbl ${run && now.includes(j) ? "onair" : ""}"><h3 style="padding:0 3px">Jury ${j}</h3><small>${es.length ? (run ? `wertet ${es.map((m) => m.short).join(", ")}` : `übernimmt ${es.map((m) => m.short).join(", ")}`) : first ? `ab ${clock(S.T[first.id].start)}: ${first.short}` : "fertig für heute"}</small>
          <div class="st">${seats.map((s) => html`<button aria-label="${num(j, s.k)} ${s.n}${s.out ? ", fehlt" : ""}" class=${s.out && !s.sub ? "bad" : s.sub ? "res" : ""} @click=${on(() => { V.seat = { j, k: s.k }; U.dlg = "seat"; })}><b>${num(j, s.k)}</b><span>${s.out && !s.sub ? html`${ico("warn")} ${s.n}` : s.sub ?? s.n}</span></button>`)}</div>
          <small style="margin-top:4px">Ersatz: ${reserve.map((r) => (seats.some((x) => x.sub === r.n) ? `${r.n} (im Einsatz)` : `${r.n} (${r.t})`)).join(", ")}</small></div>`;
      };
      const seatDlg = () => {
        const { j, k } = V.seat, { seats, reserve } = M.seats[j], q = seats.find((x) => x.k === k), key = `seat-${j}${k}`, res = reserve.filter((r) => r.t === k[0] && !seats.some((x) => x.sub === r.n)), close = () => (U.dlg = null);
        return Live.dlg(`Jury ${j}, Platz ${num(j, k)}: ${q.n}`, html`<div class="row wrap">${q.out ? html`<button class="btn" @click=${on(() => { q.out = false; delete q.sub; close(); toast(`${q.n} ist da`); })}>${ico("check")}Ist da</button>${q.sub ? html`<span>${q.sub} sitzt auf dem Platz</span>` : html`<button class="btn" ?disabled=${!!called(key)} @click=${on(() => { const g = gaps().find((x) => x.key === key); g ? call(g) : toast("Diese Jury hat heute keinen Einsatz mehr"); close(); })}>${ico("mic")}${called(key) ? "Ist gemeldet" : "Ausrufen lassen"}</button>${res.map((r) => html`<button class="btn go" @click=${on(() => { q.sub = r.n; close(); toast(`${r.n} übernimmt ${num(j, k)}`); })}>${r.n} (${r.k}) einsetzen</button>`)}${res.length ? nothing : html`<small>Kein Ersatz für diese Aufgabe frei</small>`}`}` : html`<button class="btn" @click=${on(() => { q.out = true; })}>${ico("x")}Fehlt</button>`}</div>`);
      };
      const max = Math.max(6, ...pc.map((x) => x.need));
      return html`<div class="live ju">${Live.top("Juryleitung", html`<div class="btns"><button class="btn small" @click=${on(() => (U.dlg = "plan"))}>${ico("clock")}Ablauf</button><button class="btn small" @click=${on(() => (U.dlg = "load"))}>${ico("gavel")}Belastung</button></div>`)}<div class="lv">
        ${Live.current(() => html`<div class="rds">${Live.ready(now)}</div>`)}
        ${Live.next(8, (x) => (juryOf(x.e, x.s) ? html`<span class="chip">Jury ${juryOf(x.e, x.s)}</span>` : nothing))}
        <div class="mid"><section class="panel"><div class="tables">${[1, 2].map(table)}</div></section>
          <section class="panel" style="flex:1;display:flex;flex-direction:column"><div class="row"><h2 class="grow">Tempo der Wertung</h2><small>${!done.length ? "Noch keine Wertung" : Math.abs(avg) < 0.1 ? "genau im Rahmen" : `im Schnitt ${mmss(Math.abs(avg))} ${avg > 0 ? "länger" : "kürzer"}`}</small></div>
            <div class="tempo">${pc.map((x) => html`<div class=${x.run ? "run" : ""} title="${x.s.title}, Jury ${x.jury}: ${mmss(x.need)}, geplant ${x.plan}:00">${mmss(x.need)}<i class=${!x.run && x.need > x.plan + 0.3 ? "hi" : ""} style="height:${(x.need / max) * 72}%"></i><u style="bottom:${(x.plan / max) * 72}%"></u></div>`)}</div><small>Letzte ${pc.length} Küren, die neueste rechts. Strich: geplant.</small></section></div>
        <div class="str"><section class="panel scr warns"><h2>Warnungen <span class="chip ${warns.length ? "warn" : "ok"}">${warns.length}</span></h2>${warns.map((w) => html`<div class="alert ${w.bad ? "bad" : ""}">${ico("warn")}<span class="grow">${w.text}</span>${w.g ? html`<button class="btn small" ?disabled=${!!called(w.g.key)} @click=${on(() => call(w.g))}>${called(w.g.key) ? "Gemeldet" : "Ausrufen"}</button>` : nothing}</div>`)}</section>
          <section class="panel">${stream(W, V.me)}</section></div></div>
        ${U.dlg === "plan" ? Live.dlg("Ablauf", Live.plan()) : U.dlg === "seat" ? seatDlg() : U.dlg === "load" ? Live.dlg("Belastung über den Tag", html`<p class="small muted">Zeit am Tisch ohne Pause von mehr als 5 min</p>${ld.map((r) => html`<div class="ld ${r.end < S.now ? "past" : ""}"><span class="num">${clock(r.start)}</span><b>Jury ${r.j}</b><span class="lb-bar"><i class=${r.end - r.start > 120 ? "hi" : ""} style="width:${Math.min(100, ((r.end - r.start) / 180) * 100)}%"></i></span><span class="num">${mins(r.end - r.start)}</span></div><small>${r.es.map((e) => e.short).join(", ")}</small>`)}`) : nothing}</div>`;
    },
  };
}
