// 5: where the delay comes from, where it goes, and how to win it back.
{
  const V = { on: new Set(), lost: 0 };
  C.sollist = {
    n: 5, name: "Soll und Ist", q: "Can everyone see at a glance where time was lost, where buffers catch it, and what would win it back?",
    f: [["5A", "Published plan above, live prediction below. Slanted ribbons are delay, straight ones are on time"], ["5B", "Delay curve over the day: steps up where time was lost, drops where it is absorbed"], ["5C", "Catch-up options with the minutes each one really wins, previewed before anything changes"], ["5D", "What if we lose another 5, 10, 15 minutes"], ["5E", "Fixed points checked against each scenario"]],
    after() { const w = document.querySelector(".si-plot")?.clientWidth; if (w && w !== V.w) { V.w = w; requestAnimationFrame(draw); } },
    view() {
      const now = S.now + V.lost, live = compute(S.plan, S.prog, now, S.base), levers = leversOf(S.plan, S.T);
      const run = (ids) => { const p = structuredClone(S.plan); levers.filter((l) => ids.has(l.id)).forEach((l) => l.apply(p)); return p; };
      const chosen = new Set(levers.filter((l) => V.on.has(l.id)).map((l) => l.id)), plan2 = run(chosen), next = compute(plan2, S.prog, now, S.base);
      const main = strandOf(S.plan, "main").filter((e) => S.base[e.id] && !isEmpty(e)), W = Math.max(700, V.w ?? 1000), px = (t) => ((t - 520) / (1230 - 520)) * W;
      const has = chosen.size > 0, Y = { a: 26, b: 128, c: 230 }, hgt = has ? 268 : 166;
      const lateSum = (T) => main.reduce((m, e) => m + (T[e.id].status === "planned" ? Math.max(0, T[e.id].start - S.base[e.id].start) : 0), 0);
      const gain = (l) => { const c = new Set(chosen); c.has(l.id) ? c.delete(l.id) : c.add(l.id); const T = compute(run(c), S.prog, now, S.base), best = Math.max(...main.map((e) => Math.abs(next[e.id].start - T[e.id].start))); return Math.round(best); };
      const band = (T, y, src) => main.map((e) => { const t = src ? src[e.id] : T[e.id], w = px(t.end) - px(t.start); return svg`<g data-d=${discOf(e)}><rect x=${px(t.start)} y=${y} width=${Math.max(1, w - 1.5)} height="34" rx="3" class=${T[e.id]?.status === "done" && !src ? "dn" : ""}><title>${e.title} ${clock(t.start)}–${clock(t.end)}</title></rect>${w > e.short.length * 8 + 6 ? svg`<text x=${px(t.start) + w / 2} y=${y + 22} class="in">${e.short}</text>` : nothing}</g>`; });
      const rib = (A, B, y) => main.map((e) => { const a = A[e.id], b = B[e.id], late = b.start - a.start; return svg`<path data-d=${discOf(e)} class="rib ${Math.abs(late) >= 2 ? "l" : ""}" d="M${px(a.start)} ${y + 34}L${px(a.end) - 1.5} ${y + 34}L${px(b.end) - 1.5} ${y + 102}L${px(b.start)} ${y + 102}z"></path>`; });
      const pts = (T) => main.map((e) => [px(T[e.id].start), T[e.id].start - S.base[e.id].start, e]), P = pts(live), P2 = pts(next), top = Math.max(20, ...P.map((q) => q[1])) * 1.15, dy = (m) => 118 - (Math.max(-3, m) / top) * 96;
      const path = (Q) => Q.map(([x, m], i) => `${i ? "H" + x + "V" : "M" + x + " "}${dy(m)}`).join("") + `H${px(live.award?.end ?? 1200)}`;
      const peak = P.reduce((m, q) => (q[1] > m[1] ? q : m)), drops = P.map((q, i) => [q, i ? P[i - 1][1] - q[1] : 0]).filter((d) => d[1] >= 3);
      const fixes = main.filter((e) => e.fixed != null && live[e.id].status === "planned"), endOf = (T) => T[main.at(-1).id].end;
      return html`${headBar("Soll und Ist")}
      <div class="page">
        <div class="si-kpi"><div><span>Verzug jetzt</span><b class="num">${signed(S.offset)} min</b></div><div><span>Größter Verzug noch</span><b class="num">${signed(Math.max(0, ...P.filter((q) => live[q[2].id].status === "planned").map((q) => q[1])))} min</b></div><div><span>Ende laut Plan</span><b class="num">${clock(endOf(S.base))}</b></div><div><span>Ende laut Prognose</span><b class="num">${clock(endOf(live))}</b></div></div>
        <section class="panel si-plot-p"><div class="si-plot"><svg width=${W} height=${hgt + 150} role="img" aria-label="Plan und Prognose im Vergleich">
          ${Array.from({ length: 12 }, (_, i) => 540 + i * 60).map((t) => svg`<line x1=${px(t)} x2=${px(t)} y1="20" y2=${hgt + 122} class="gr"></line><text x=${px(t)} y=${hgt + 142} class="ax">${clock(t)}</text>`)}
          <text x="4" y="18" class="lb">Soll, veröffentlicht</text>${rib(S.base, live, Y.a)}${band(live, Y.a, S.base)}${band(live, Y.b)}
          <text x="4" y=${Y.b - 6} class="lb halo">Ist und Prognose</text>
          ${has ? svg`${rib(live, next, Y.b)}${band(next, Y.c)}<text x="4" y=${Y.c - 6} class="lb halo">Mit deinen Maßnahmen</text>` : nothing}
          <g transform="translate(0 ${hgt})"><text x="4" y="14" class="lb halo">Verzug in Minuten</text><line x1="0" x2=${W} y1=${dy(0)} y2=${dy(0)} class="z"></line><path d="${path(P)}V${dy(0)}H${P[0][0]}z" class="ar"></path><path d=${path(P)} class="dl"></path>${has ? svg`<path d=${path(P2)} class="dl two"></path>` : nothing}
            <text x=${Math.min(W - 60, peak[0] + 5)} y=${dy(peak[1]) - 5} class="pk halo">${signed(peak[1])}</text>
            ${drops.map(([q, d]) => svg`<text x=${q[0] + 6} y=${dy(q[1]) - 6} class="dr halo">−${Math.round(d)} aufgefangen</text>`)}</g>
          <line x1=${px(S.now)} x2=${px(S.now)} y1="0" y2=${hgt + 122} class="nw"></line></svg></div></section>
        <div class="si-2"><section class="panel"><div class="row wrap"><h2 class="grow">Zeit aufholen</h2><button class="btn small go" ?disabled=${!has} @click=${on(() => { edit("Maßnahmen übernommen", (p) => { levers.filter((l) => chosen.has(l.id)).forEach((l) => l.apply(p)); }); V.on.clear(); toast("Maßnahmen übernommen", true); })}>${chosen.size || ""} Übernehmen</button></div>
          ${levers.map((l) => { const g = gain(l); return html`<label class="lev"><input type="checkbox" .checked=${chosen.has(l.id)} @change=${on(() => (V.on.has(l.id) ? V.on.delete(l.id) : V.on.add(l.id)))}><span class="grow">${l.label}<small>${l.note}</small></span><b class="num ${g ? "" : "muted"}">${g ? `−${g} min` : "bringt nichts"}</b></label>`; })}${levers.length ? nothing : html`<p class="muted">Keine Maßnahmen mehr möglich.</p>`}</section>
          <section class="panel"><h2>Was, wenn noch Zeit verloren geht?</h2><div style="margin:10px 0 14px">${seg([[0, "Nichts"], [5, "5 min"], [10, "10 min"], [20, "20 min"], [30, "30 min"]], V.lost, (v) => (V.lost = v))}</div>
            <h3>Fixpunkte</h3><table><thead><tr><th></th><th>Fix</th><th>Prognose</th>${has ? html`<th>Mit Maßn.</th>` : nothing}</tr></thead><tbody>${fixes.map((e) => html`<tr><td>${e.short}<small>${e.fixedWhy ?? ""}</small></td><td class="num">${clock(e.fixed)}</td>${[live, ...(has ? [next] : [])].map((T) => html`<td class="num"><span class="chip ${T[e.id].late >= 1 ? "bad" : "ok"}">${ico(T[e.id].late >= 1 ? "warn" : "check")}${clock(T[e.id].start)}</span></td>`)}</tr>`)}
              <tr><td>Ende des Tages</td><td class="num">${clock(S.plan.strands[0].close)}</td>${[live, ...(has ? [next] : [])].map((T) => html`<td class="num"><span class="chip ${endOf(T) > S.plan.strands[0].close ? "bad" : "ok"}">${ico(endOf(T) > S.plan.strands[0].close ? "warn" : "check")}${clock(endOf(T))}</span></td>`)}</tr></tbody></table>
            <p class="small muted" style="margin:12px 0 8px">Die Prognose als neuen Plan veröffentlichen setzt den Verzug für alle auf null.</p><button class="btn small" @click=${on(() => { S.shift += S.offset; S.base = compute(S.plan, S.prog, S.now, S.base); recompute(); toast("Neuer Soll-Stand veröffentlicht"); })}>Neuen Soll-Stand veröffentlichen</button></section></div>
      </div>`;
    },
  };
}
