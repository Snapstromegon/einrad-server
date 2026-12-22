// 9: the announcer's screen, everything on one screen: running act, own plan for the next block, messages.
{
  const W = { hasPlan: true }, V = { me: ["mod", "medien"], say: "" };
  const sum = (l) => l.reduce((n, p) => n + readSecs(msg(p).text), 0);
  const msg = (p) => M.list.find((m) => m.id === p.m);
  /** Struck items stay in the plan until moderation clears them. */
  const struck = (p) => (p.done ? `angesagt ${clock(p.done)}` : over(msg(p)));
  /** The next time the microphone is free: now, or when the running act ends. */
  const block = () => {
    const c = current(), n = upcoming(1)[0];
    if (!c) return { live: true, secs: n ? Math.max(0, n.t - S.now) * 60 : 0, what: n ? "Vor dem Start" : "Programm beendet" };
    const wait = c.key === "a", from = wait ? S.T[c.s.id].actEnd : S.now, to = c.key === "b" || c.key === "w" ? c.to : n?.t ?? c.to;
    return { live: !wait, from, secs: Math.max(0, to - from) * 60, what: wait ? `Nach „${c.s.title}“` : c.key === "j" ? "Jury wertet" : c.key === "w" ? "Einfahren" : c.phase };
  };
  const intro = () => {
    const x = upcoming(1)[0], c0 = current(), pl = c0?.e.type === "award" && (Award.now(c0.e) ?? Award.next(c0.e));
    if (pl) return html`${pl.p.p}. Platz in der Kategorie ${pl.a.title}: <b>${pl.s ? whoOf(pl.s) : "noch offen"}</b>${pl.s ? html` vom Verein <b>${pl.s.club}</b> mit der Kür <b>${pl.s.title}</b>` : nothing}.`;
    if (!x) return "Vielen Dank und kommt gut nach Hause!";
    if (!x.s) return x.e.internal ? "Es folgt eine kurze Pause." : x.e.say ?? `Es folgt: ${x.e.title}.`;
    const c = catOf(x.e, x.s);
    return html`${x.s.kind === "finalist" ? "Im Finale startet jetzt" : x.s.video ? "Als Nächstes sehen wir auf der Leinwand" : "Als Nächstes auf der Fläche"}: <b>${x.s.people && x.e.disc !== "g" ? x.s.people.map((p) => p.n).join(" und ") : x.s.club || x.s.title}</b>${x.s.club && x.e.disc !== "g" ? html` vom Verein <b>${x.s.club}</b>` : nothing}${x.s.kind === "act" ? html` mit der Kür <b>${x.s.title}</b>` : nothing}, in der Kategorie ${c.title}.`;
  };
  const RANK = { now: 0, soon: 1, any: 2 };
  /** Fills the time left: urgent ones always, then what fits, longest unsaid first. */
  const fill = (secs) => {
    let left = secs - sum(M.plan.filter((p) => !struck(p))), n = 0;
    for (const m of M.list.filter((m) => m.to.includes("mod") && !m.info && !over(m) && !planned(m) && (m.prio === "any" || !doneBy(m, "mod"))).sort((a, b) => RANK[a.prio] - RANK[b.prio] || (doneBy(a, "mod")?.t ?? 0) - (doneBy(b, "mod")?.t ?? 0))) {
      if (m.prio !== "now" && readSecs(m.text) > left) continue;
      M.plan.push({ id: ++M.n, m: m.id, done: null }); left -= readSecs(m.text); n++;
    }
    toast(n ? `${n} Hinweise eingeplant` : "Nichts passt mehr in diesen Block");
  };
  const swap = (p, d) => { const open = M.plan.filter((x) => !struck(x)), o = open[open.indexOf(p) + d]; if (o) { const a = M.plan.indexOf(p), b = M.plan.indexOf(o); [M.plan[a], M.plan[b]] = [o, p]; } };
  C.moderation = {
    n: 9, name: "Moderation", q: "Does the announcer have the running act, the plan for the next block and all messages on one screen, without scrolling the page?",
    f: [["9A", "One screen on 16:9 and iPad Air, portrait and landscape. Only lists scroll inside themselves"], ["9B", "Plan for the next moderation block: pick from messages, add your own line, reorder, see whether it fits the time"], ["9C", "Ticking strikes an item through; it stays until you tidy up. Expired or solved ones are struck too, with the reason. Unsaid ones carry over to the next block"], ["9D", "“Füllen” suggests what fits into the seconds left"], ["9E", "Message stream of all my roles, in and out, with the input below"], ["9F", "Ready-to-read introduction for the next act"], ["9G", "Full running order in a popup"], ["9H", "Signal whether the jury is ready, and a button to say that moderation is"], ["9I", "During an award ceremony: place, name, club and act to read out"]],
    view() {
      const b = block(), open = M.plan.filter((p) => !struck(p)), dn = M.plan.filter(struck), need = sum(open);
      return html`<div class="live mo">${Live.top("Moderation", html`<div class="btns"><button class="btn small" @click=${on(() => (U.dlg = "plan"))}>${ico("clock")}Ablauf</button></div>`)}<div class="lv">
        ${Live.current()}${Live.next(8)}
        <div class="mid"><section class="panel blk ${b.live ? "" : "wait"}"><div class="row"><div class="grow"><small>${b.live ? "Mikro frei" : `Nächster Block, ca. ${clock(b.from)}`}</small><h2>${b.what}</h2></div><b class="num left">${mmss(b.secs / 60)}</b></div>
            <div class="meter ${need > b.secs ? "too" : ""}"><i style="width:${Math.min(100, (need / Math.max(1, b.secs)) * 100)}%"></i></div>
            <div class="row"><small class="grow">${open.length ? `${open.length} geplant, etwa ${need} s${need > b.secs ? ": passt nicht ganz" : ""}` : "Noch nichts geplant"}</small>${dn.length ? html`<button class="btn small flat" @click=${on(() => (M.plan = open))}>Aufräumen</button>` : nothing}<button class="btn small" @click=${on(() => fill(b.secs))}>Füllen</button></div>
            <div class="pl">${[...open, ...dn].map((p) => { const m = msg(p), why = struck(p), i = open.indexOf(p); return html`<div class="pi ${m.prio} ${why ? "dn" : ""}"><input type="checkbox" aria-label="Angesagt: ${m.text}" .checked=${!!p.done} ?disabled=${why && !p.done} @change=${on(() => { if (p.done) { m.done = m.done.filter((d) => !(d.r === "mod" && d.t === p.done)); p.done = null; } else { p.done = S.now; m.done.push({ r: "mod", t: S.now }); } })}><div class="grow"><p>${m.text}</p><small>${teamOf(m.from)[0]}, ${why ?? `${readSecs(m.text)} s`}${!why && m.prio === "now" ? html` <span class="chip bad">Sofort</span>` : nothing}</small></div>${why ? nothing : html`<span class="bt"><button aria-label="früher" ?disabled=${!i} @click=${on(() => swap(p, -1))}>${ico("up")}</button><button aria-label="später" ?disabled=${i === open.length - 1} @click=${on(() => swap(p, 1))}>${ico("down")}</button><button aria-label="aus dem Plan nehmen" @click=${on(() => (M.plan = M.plan.filter((x) => x !== p)))}>${ico("x")}</button></span>`}</div>`; })}</div>
            <form class="quick" @submit=${on((ev) => { ev.preventDefault(); if (!V.say.trim()) return; M.plan.push({ id: ++M.n, m: send({ from: "mod", to: ["mod"], text: V.say.trim(), prio: "any" }), done: null }); V.say = ""; })}><input class="tx" aria-label="Eigene Ansage" placeholder="Eigene Ansage einplanen" .value=${V.say} @input=${on((ev) => (V.say = ev.target.value))}><button class="btn" aria-label="Einplanen">${ico("plus")}</button></form></section>
          <section class="panel">${Live.signal()}<div class="row"><small class="grow">${b.live ? "Zum Schluss: nächste Kür" : "Danach: nächste Kür"}</small>${(() => { const x = upcoming(1)[0]; if (!x?.s || !isStart(x.s)) return nothing; const y = M.mod[x.s.id] != null; return html`<button class="btn small mr ${y ? "yes" : ""}" aria-pressed=${String(y)} @click=${on(() => { if (y) delete M.mod[x.s.id]; else { M.mod[x.s.id] = S.now; toast("Die Musikregie sieht: Moderation bereit"); } })}>${ico(y ? "check" : "mic")}${y ? "Ich bin bereit" : "Bereit melden"}</button>`; })()}</div><p class="intro">${intro()}</p></section></div>
        <div class="str"><section class="panel">${stream(W, V.me)}</section></div></div>
        ${U.dlg === "plan" ? Live.dlg("Ablauf und Höhepunkte", Live.plan()) : nothing}</div>`;
    },
  };
}
