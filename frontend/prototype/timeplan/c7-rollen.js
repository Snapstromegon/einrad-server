// 7: one plan, four audiences. Every view gets a projection of the plan.
{
  const V = { role: "public", done: new Set(), club: CLUBS[0] };
  const ROLES = [["public", "Öffentlich", "target"], ["verein", "Verein", "check"], ["orga", "Veranstalter", "grid"], ["medien", "Medien", "video"]];
  const about = (t) => clock(Math.round(t / 5) * 5);
  const inMin = (t) => (t - S.now < 1 ? "jetzt" : `in ${mins(t - S.now)}`);
  const later = (p) => strandOf(p, "main").filter((e) => S.T[e.id].status === "planned" && !isEmpty(e) && S.T[e.id].end - S.T[e.id].start > 0.5);
  const R = {
    public(p) {
      const c = current(), e = c && p.entries.find((x) => x.id === c.e.id), acts = e?.slots.filter(isStart) ?? [], i = c?.s ? acts.findIndex((s) => s.id === c.s.id) : -1, next = upcoming(1, p)[0];
      const list = later(p).reduce((o, x) => (o.at(-1)?.type === "break" && x.type === "break" ? o : [...o, x]), []);
      return html`<div class="board"><section class="b-now"><span>Jetzt</span><h2>${c?.s?.title ?? e?.title ?? "Gleich geht es los"}</h2>${c?.s ? html`<p>${c.s.riders}</p><p class="mu">${c.s.club}</p>` : html`<p class="mu">${c?.phase === "Einfahren" ? "Die Fahrerinnen und Fahrer wärmen sich auf" : ""}</p>`}
          ${acts.length ? html`<div class="dots" data-d=${discOf(e)}><b>${e.title}</b><span>${acts.map((_, k) => html`<i class=${k < i ? "d" : k === i ? "c" : ""}></i>`)}</span></div>` : nothing}</section>
        <section class="b-next"><span>Danach</span><h3>${next?.s?.title ?? next?.e.title ?? "Ende"}</h3><p class="mu">${next?.s?.riders ?? ""}</p></section>
        <section class="b-list"><span>Heute noch</span>${list.slice(0, 9).map((x) => html`<div class=${x.type ?? ""} data-d=${discOf(x)}><time class="num">${about(S.T[x.id].start)}</time><i></i><b>${x.title}</b></div>`)}<p class="mu">Zeiten sind ungefähr${S.offset > 5 ? `. Wir sind etwa ${Math.round(S.offset / 5) * 5} Minuten später dran` : ""}.</p></section></div>`;
    },
    verein(p) {
      const rows = p.entries.flatMap((e) => (e.strand === "warm" ? (e.club === V.club || (e.type === "openwarm" && p.entries.some((m) => m.strand === "main" && m.disc === e.disc && m.slots.some((s) => s.club === V.club))) ? [{ e, t: S.T[e.id].start, end: S.T[e.id].end, warm: 1 }] : []) : e.slots.filter((s) => s.club === V.club).map((s) => ({ e, s, t: S.T[s.id].start, end: S.T[s.id].end })))).sort((a, b) => a.t - b.t);
      const nx = rows.find((r) => r.s && r.t > S.now);
      return html`<div class="phone"><select class="btn" aria-label="Verein" @change=${on((ev) => (V.club = ev.target.value))}>${CLUBS.map((c) => html`<option ?selected=${c === V.club}>${c}</option>`)}</select>
        ${nx ? html`<section class="hero" data-d=${discOf(nx.e)}><span>Eure nächste Kür</span><h2>${nx.s.title}</h2><p>${nx.s.riders}</p><b class="num big">${clock(nx.t)}</b><p>${inMin(nx.t)}, ${nx.t - 15 > S.now ? html`spätestens um <b>${clock(nx.t - 15)}</b> am Einlass sein` : html`<b>jetzt zum Einlass kommen</b>`}</p></section>` : html`<section class="hero"><h2>Alle Küren gefahren</h2></section>`}
        <ol class="mine">${rows.filter((r) => r.end > S.now - 60).map((r) => html`<li class=${r.end < S.now ? "past" : ""} data-d=${discOf(r.e)}><time class="num">${clock(r.t)}</time><i class=${r.warm ? "w" : ""}></i><span><b>${r.warm ? r.e.title : r.s.title}</b><small>${r.warm ? `Einfahrhalle, bis ${clock(r.end)}` : `${r.s.riders} · ${r.e.title}`}</small></span></li>`)}</ol></div>`;
    },
    orga(p) {
      const done = p.entries.flatMap((e) => (e.strand === "main" ? e.slots.filter(isStart) : [])), n = done.filter((s) => ["done", "judge"].includes(S.T[s.id].status)).length;
      return html`<div class="orga"><section class="kpis"><div><span>Verzug</span><b class="num">${signed(S.offset)} min</b></div><div><span>Küren</span><b class="num">${n} von ${done.length}</b></div><div><span>Ende</span><b class="num">${clock(S.T.award?.end ?? 0)}</b></div><div><span>Offene Punkte</span><b class="num">${S.conflicts.length}</b></div></section>
        <section class="panel"><h2>Braucht eine Entscheidung</h2>${S.conflicts.map((c) => html`<button class="alert ${c.level}" @click=${on(() => (U.sel = c.id))}>${ico("warn")}${c.text}</button>`)}${S.conflicts.length ? nothing : html`<p class="muted">Gerade nichts.</p>`}</section>
        ${p.strands.map((s) => html`<section class="panel"><h2>${rowName(s)}</h2>${strandOf(p, s.id).filter((e) => S.T[e.id].status !== "done" && !isEmpty(e)).sort((a, b) => S.T[a.id].start - S.T[b.id].start).slice(0, 8).map((e) => html`<button class="ol" data-d=${discOf(e)} @click=${on(() => (U.sel = e.id))}><time class="num">${clock(S.T[e.id].start)}</time><span class="grow"><b>${e.title}</b><span class="bar">${phases(e)}</span></span>${e.internal ? ico("off") : nothing}${e.fixed != null ? ico("lock") : nothing}<small class="num">${mins(S.T[e.id].end - S.T[e.id].start)}</small></button>`)}</section>`)}</div>`;
    },
    medien(p) {
      const NAMES = { foto: "Foto", video: "Video", stream: "Livestream", social: "Social Media" };
      const q = [...p.markers.filter((m) => m.kind in NAMES).map((m) => ({ id: m.id, k: m.kind, text: m.text, t: markT(m), e: p.entries.find((e) => e.id === m.to || e.members?.some((x) => x.id === m.to)) ?? { title: "" } })), ...p.entries.flatMap((e) => (e.type === "press" ? [{ id: e.id, k: "social", text: `${e.title} (${e.place})`, t: S.T[e.id].start, e }] : []))].sort((a, b) => a.t - b.t);
      const todo = q.filter((c) => !V.done.has(c.id) && c.t > S.now - 15), first = todo[0], onair = q.filter((c) => c.k === "stream");
      return html`<div class="med"><section class="cue-now ${first && first.t - S.now < 5 ? "hot" : ""}">${first ? html`<span>${ico(first.k)}${NAMES[first.k]}</span><b class="num big">${first.t < S.now ? "jetzt" : mmss(first.t - S.now)}</b><h2>${first.text}</h2><p>${first.e.title}, ${clock(first.t)}</p><button class="btn go" @click=${on(() => V.done.add(first.id))}>${ico("check")}Erledigt</button>` : html`<h2>Alles im Kasten</h2>`}</section>
        <section class="panel"><h2>Warteschlange</h2>${todo.slice(1).map((c, i, a) => html`${i && c.t - a[i - 1].t > 25 ? html`<p class="free">${mins(c.t - a[i - 1].t)} frei</p>` : nothing}<label class="lev"><input type="checkbox" @change=${on(() => V.done.add(c.id))} .checked=${false}><time class="num">${clock(c.t)}</time>${ico(c.k)}<span class="grow">${c.text}<small>${c.e.title}</small></span></label>`)}</section>
        <section class="panel"><h2>Auf Sendung</h2>${onair.map((c) => html`<div class="lev">${ico("stream")}<time class="num">${clock(c.t)}</time><span class="grow">${c.text}<small>${S.T[c.e.id]?.cause.type === "fixed" ? "Fixzeit hält" : "wandert mit"}</small></span></div>`)}<h2 style="margin-top:16px">Fürs Podest noch zu fotografieren</h2><p class="muted small">Kategorien ohne Kürfoto</p>${later(p).filter((e) => e.kind === "block" && !e.final).slice(0, 5).map((e) => html`<div class="lev"><time class="num">${clock(S.T[e.id].warmEnd)}</time><span class="grow">${e.title}<small>${e.slots.length} Küren</small></span></div>`)}</section></div>`;
    },
  };
  C.rollen = {
    n: 7, name: "Rollen-Linse", q: "One plan, four audiences: does each role get what it needs and nothing it should not see?",
    f: [["7A", "Public board: rounded times, no internal entries (they show as Pause)"], ["7B", "Club phone view: next act, when to be at the entrance"], ["7C", "Organizer: all halls plus open decisions"], ["7D", "Media: cue queue with countdown, free gaps, on-air times"]],
    view() {
      return html`${headBar("Zeitplan nach Rolle", !["public", "verein"].includes(V.role))}<div class="roles" role="tablist">${ROLES.map(([k, n, i]) => html`<button role="tab" aria-selected=${String(V.role === k)} @click=${on((ev) => { V.role = k; U.sel = null; ev.currentTarget.scrollIntoView({ inline: "center", block: "nearest" }); })}>${ico(i)}${n}</button>`)}<a href="#moderation">${ico("mic")}Moderation</a><a href="#juryleitung">${ico("gavel")}Juryleitung</a></div><div class="page r-${V.role}">${!S.pub && ["public", "verein"].includes(V.role) ? html`<section class="panel unp">${ico("clock")}<h2>Der Zeitplan ist noch nicht veröffentlicht</h2><p class="muted">Sobald er feststeht, findest du hier die Startzeiten.</p></section>` : R[V.role](project(S.plan, V.role))}</div>`;
    },
  };
  window.setRole = (r) => { V.role = r; draw(); };
}
