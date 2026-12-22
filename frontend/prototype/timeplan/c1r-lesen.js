// 1r: the timeplan to look at. Same drawing as 1 and 1v; nothing can be changed.
{
  const V = { as: null };
  const base = () => C[(V.as ??= innerWidth <= 700 ? "vertikal" : "schnittplatz")];
  TL.layouts = () => seg([["schnittplatz", "Waagerecht"], ["vertikal", "Senkrecht"]], V.as, (v) => { V.as = v; U.sel = null; setTimeout(() => base().enter()); });
  TL.act = null; // the act that was clicked, marked in the info panel
  /** Everything about an entry or one category of a double jury, without inputs. */
  TL.info = () => {
    const e = U.sel && entry(U.sel);
    if (!e) return nothing;
    const c = partOf(U.sel), t = S.T[c.id], b = S.base[c.id], slots = e.slots.filter((s) => c === e || s.cat === c.id), line = (k, v) => html`<div class="f"><span>${k}</span><b>${v}</b></div>`;
    return html`<aside class="sheet" aria-label="Informationen"><header><div class="grow">${c.members ? html`<span class="small muted">${statusText[t.status]}</span><h2 style="margin-top:5px">${c.members.map((m) => m.title).join(", ")}</h2>` : html`<span class="code" data-d=${discOf(c)}>${c.short}</span> <span class="small muted">${statusText[t.status]}</span><h2 style="margin-top:5px">${c.title}</h2>`}</div><button class="btn flat" aria-label="Schließen" @click=${on(() => (U.sel = null))}>${ico("x")}</button></header>
      ${line("Zeit", `${clock(t.start)} – ${clock(t.end)}`)}${b && Math.abs(b.start - t.start) >= 1 ? line("Geplant", `${clock(b.start)} – ${clock(b.end)}`) : nothing}${e.fixed != null ? line("Fester Start", `${clock(e.fixed)}${e.fixedWhy ? `, ${e.fixedWhy}` : ""}`) : nothing}${t.warm ? line("Einfahren", `${clock(t.start)} – ${clock(t.start + t.warm)}`) : nothing}${e.jury || e.members ? line("Jury", juriesOf(e).join(" und ")) : nothing}${e.place ? line("Ort", e.place) : nothing}${e.who ? line("Eingeteilt", whoText(e) || "niemand") : nothing}
      ${c !== e ? html`<p class="small" style="padding:8px 0">${ico("link")} Im Wechsel mit ${e.members.filter((m) => m !== c).map((m) => m.title).join(" und ")}</p>` : nothing}
      ${e.type === "award" ? html`<h3 style="margin:12px 0 4px">Geehrt werden</h3><ol>${(e.awards ?? []).map((a) => html`<li><span class="grow small"><b>${a.title}</b><br>${Award.sort(a.places).map((p) => `${p.p}.`).join(" ")} Platz</span></li>`)}</ol>` : nothing}
      ${slots.length ? html`<h3 style="margin:12px 0 4px">Startfolge</h3><ol>${slots.map((s) => html`<li class=${TL.act === s.id ? "hit" : ""} style=${S.T[s.id].status === "done" ? "opacity:.55" : ""}><time style="width:46px">${clock(S.T[s.id].start)}</time><span class="grow small"><b>${s.video ? ico("video") : nothing}${s.title}</b>${c.members ? html` <span class="code" data-d=${catOf(e, s).disc}>${catOf(e, s).short}</span>` : nothing}<br>${s.kind === "break" ? `${s.dur} min` : `${s.riders}${s.club && e.disc !== "g" ? `, ${s.club}` : ""}`}</span></li>`)}</ol>` : nothing}</aside>`;
  };
  C.lesen = {
    n: "1r", name: "Zeitplan lesen", days: true, ro: true, q: "Can everyone on the team look something up in the timeplan without any risk of changing it?",
    f: [["1rA", "The same timeline as 1 and 1v, with all zoom levels and days, but nothing can be dragged, added or edited"], ["1rB", "Switch between horizontal and vertical; phones start vertical"], ["1rC", "Click a category, act or entry for its details: planned and current times, warm-up, jury, place, who works there, running order"], ["1rD", "Live: the current time and delay move along. Conflicts and editing tools are hidden"], ["1rE", "Internal view for the team. What the public may see is in 7"]],
    enter() { base().enter(); },
    after() { base().after?.(); },
    view() { return base().view(); },
  };
}
