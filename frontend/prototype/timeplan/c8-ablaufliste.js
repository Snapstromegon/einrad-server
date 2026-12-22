// 8: the rundown for a phone in one hand. Everything editable in place.
{
  const V = { open: new Set(), past: false, hall: "main", edit: false, time: null };
  const quick = (e) => html`<div class="qk">
    ${e.kind === "block" ? html`<label>Einfahren ${step(e.warm, doing("Einfahrzeit", () => Edit.add(e.id, "warm", -5)), doing("Einfahrzeit", () => Edit.add(e.id, "warm", 5)))}</label>` : html`<label>Dauer ${step(e.dur, doing("Dauer", () => Edit.add(e.id, "dur", -5, 5)), doing("Dauer", () => Edit.add(e.id, "dur", 5)))}</label>`}
    ${locked(e.id) ? nothing : html`<button class="btn small" @click=${doing(e.fixed != null ? "Fixzeit gelöst" : `Fix um ${clock(S.T[e.id].start)}`, () => Edit.set(e.id, { fixed: e.fixed != null ? null : Math.round(S.T[e.id].start / 5) * 5 }))}>${ico("lock")}${e.fixed != null ? "Lösen" : "Fixieren"}</button>`}
    <button class="btn small" @click=${on(() => (U.sel = e.id))}>Alles bearbeiten</button></div>`;
  C.ablaufliste = {
    n: 8, name: "Ablaufliste", q: "What is the simplest list that still shows time, delay and proportions, and can be edited with one thumb?",
    f: [["8A", "One row per category; the bar shows its real length and its phases"], ["8B", "Tap to open acts and quick controls in place"], ["8C", "Reorder mode with large arrows, and a plus between rows to insert a break"], ["8D", "Only changed times show the old one struck through"], ["8E", "Halls mixed into one list or separate; finished parts fold away"]],
    view() {
      const all = S.plan.entries.filter((e) => (V.hall === "all" || e.strand === V.hall) && !isEmpty(e) && !(e.type === "buffer" && S.T[e.id].end - S.T[e.id].start < 0.5 && !V.edit)), sorted = V.hall === "main" ? all : [...all].sort((a, b) => S.T[a.id].start - S.T[b.id].start);
      const past = sorted.filter((e) => S.T[e.id].status === "done"), list = V.past ? sorted : sorted.filter((e) => S.T[e.id].status !== "done"), longest = Math.max(...all.map((e) => S.T[e.id].end - S.T[e.id].start));
      return html`${headBar("Ablauf · Samstag")}
      <div class="page lst"><div class="tools">${seg([["main", "Haupthalle"], ["warm", "Einfahren"], ["all", "Alles"]], V.hall, (v) => (V.hall = v))}<button class="btn small" aria-pressed=${V.edit} @click=${on(() => (V.edit = !V.edit))}>${V.edit ? html`${ico("check")}Fertig` : html`${ico("up")}Umordnen`}</button></div>
        ${S.conflicts.filter((c) => V.hall === "all" || entry(c.id)?.strand === V.hall).map((c) => html`<button class="alert ${c.level}" @click=${on(() => (U.sel = c.id))}>${ico("warn")}${c.text}</button>`)}
        ${past.length ? html`<button class="fold" @click=${on(() => (V.past = !V.past))}>${ico(V.past ? "up" : "down")}${past.length} beendete Einträge ${V.past ? "ausblenden" : "anzeigen"}</button>` : nothing}
        <ol>${list.map((e) => {
          const t = S.T[e.id], b = S.base[e.id], open = V.open.has(e.id) || (t.status === "run" && !V.open.has(`-${e.id}`)), moved = b && Math.abs(t.start - b.start) >= 2, n = e.slots.filter(isStart).length;
          const toggle = () => { if (t.status === "run") V.open.has(`-${e.id}`) ? V.open.delete(`-${e.id}`) : V.open.add(`-${e.id}`), V.open.delete(e.id); else V.open.has(e.id) ? V.open.delete(e.id) : V.open.add(e.id); };
          return html`<li class="${t.status} ${e.internal ? "internal" : ""}" data-d=${discOf(e)}>
            <div class="rw"><button class="hd" aria-expanded=${String(open)} @click=${on(toggle)}><span class="tm"><time class="num">${clock(t.start)}</time>${moved ? html`<s class="num">${clock(b.start)}</s>` : nothing}</span>
              <span class="grow"><b>${e.title}</b><small>${V.hall === "all" ? `${rowName(rowOf(e.strand))} · ` : ""}${n ? `${n} ${n === 1 ? "Kür" : "Küren"} · ` : ""}${mins(t.end - t.start)}${e.fixed != null ? html` · ${ico("lock")}fix` : nothing}${e.internal ? html` · ${ico("off")}intern` : nothing}</small><span class="bar" style="width:${Math.max(3, ((t.end - t.start) / longest) * 100)}%">${phases(e)}${t.status === "run" ? html`<u style="left:${Math.min(100, ((S.now - t.start) / (t.end - t.start)) * 100)}%"></u>` : nothing}</span></span></button>
              ${V.edit ? html`<span class="mv"><button aria-label="${e.short} früher" ?disabled=${locked(e.id)} @click=${doing("Verschoben", () => Edit.move(e.id, -1))}>${ico("up")}</button><button aria-label="${e.short} später" ?disabled=${locked(e.id)} @click=${doing("Verschoben", () => Edit.move(e.id, 1))}>${ico("down")}</button></span>` : nothing}</div>
            ${open && !V.edit ? html`<div class="in">${quick(e)}${e.slots.map((s) => { const q = S.T[s.id]; return html`<div class="ac ${q.status}"><time class="num">${clock(q.start)}</time>${e.members ? html`<span class="code" data-d=${catOf(e, s).disc}>${catOf(e, s).short}</span>` : nothing}<span class="grow"><b>${s.title}</b><small>${s.riders}${s.club && e.disc !== "g" ? ` · ${s.club}` : ""}</small></span><small class="chip ${q.status === "run" ? "bad" : ""}">${q.status === "planned" ? `${s.kind === "break" ? s.dur : catOf(e, s).act} + ${s.kind === "break" ? 0 : catOf(e, s).judge} min` : q.status === "run" ? "fährt" : statusText[q.status]}</small></div>`; })}</div>` : nothing}
            ${V.edit && e.strand === "main" ? html`<button class="ins" @click=${doing("Pause eingefügt", () => Edit.insertAfter(e.id, { title: "Pause", type: "break", dur: 10, min: 5 }))}>${ico("plus")}Pause</button>` : nothing}</li>`;
        })}</ol></div>`;
    },
  };
}
