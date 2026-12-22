// The check-in desk: every rider of the event once, whatever they start in.
const Desk = { find: "", show: "soon", keep: new Set(), last: null };
const SOON = 60, URGENT = 30;
/** Club fees still to pay, in euros. */
const FEES = { "TSV Neudorf": 45, "RSV Musterstadt": 0, "EV Lindental": 120 };
{
  Desk.clear = () => { Object.assign(Desk, { find: "", show: "soon", last: null }); Desk.keep.clear(); };
  const key = (club, n) => `${club}|${n}`;
  const slotsOf = () => [...S.days.flatMap((d, day) => d.plan.entries.map((e) => [day, e])), ...S.plan.pool.map((e) => [null, e])].flatMap(([day, e]) => e.slots.filter((s) => s.people && !s.video).map((s) => ({ day, e, s })));
  /** Checks people of one club in or out, for all their starts. */
  Desk.set = (club, names, on) => { for (const { s } of slotsOf()) if (s.club === club) for (const p of s.people) if (names.includes(p.n)) Object.assign(p, { in: on, at: on ? S.live : null }); };
  /** [{id, n, club, in, at, starts, next, wait}]; `wait`: minutes until the next start. */
  Desk.riders = () => {
    const all = new Map(), T = S.days.map((_, i) => (i === S.day ? S.T : timesOf(i)));
    for (const x of slotsOf()) for (const p of x.s.people) {
      const id = key(x.s.club, p.n), r = all.get(id) ?? all.set(id, { id, n: p.n, club: x.s.club, in: !!p.in, at: p.at, starts: [] }).get(id);
      r.starts.push({ ...x, t: x.day == null ? null : T[x.day][x.s.id] });
    }
    for (const r of all.values()) {
      r.starts.sort((a, b) => (a.day ?? 9) - (b.day ?? 9) || (a.t?.start ?? 0) - (b.t?.start ?? 0));
      r.next = r.starts.find((x) => x.t && x.day >= LIVE && x.t.status === "planned");
      r.wait = r.next ? r.next.t.start - S.live + (r.next.day - LIVE) * 1440 : Infinity;
    }
    return [...all.values()].sort((a, b) => a.club.localeCompare(b.club, "de") || a.n.split(" ").at(-1).localeCompare(b.n.split(" ").at(-1), "de") || a.n.localeCompare(b.n, "de"));
  };
  /** Same as normalizeName in the app: "Mueller" finds "Müller". */
  const plain = (t) => t.toLocaleLowerCase("de").replaceAll("ß", "ss").replace(/(?<=[aou])e/g, "").normalize("NFD").replace(/\p{M}/gu, "");
  const hit = (r, words) => { const text = plain([r.n, r.club, ...r.starts.flatMap((x) => [x.s.title, catOf(x.e, x.s).short, catOf(x.e, x.s).title])].join(" ")); return words.every((w) => text.includes(w)); };
  /** `note` writes the device's log. */
  Desk.view = (note) => {
    const all = Desk.riders(), open = all.filter((r) => !r.in), soon = open.filter((r) => r.wait <= SOON).sort((a, b) => a.wait - b.wait), words = plain(Desk.find).split(/\s+/).filter(Boolean);
    const lists = { soon, open, in: all.filter((r) => r.in), all }, kept = (r) => Desk.keep.has(r.id);
    const list = words.length ? all.filter((r) => hit(r, words)) : Desk.show === "soon" ? all.filter((r) => soon.includes(r) || kept(r)).sort((a, b) => a.wait - b.wait) : all.filter((r) => lists[Desk.show].includes(r) || kept(r));
    const only = words.length && list.length === 1 ? list[0] : null;
    const put = (club, rs, v) => {
      const names = rs.map((r) => r.n), text = `${rs.length === 1 ? names[0] : `${names.length} von ${club}`} ${v ? "eingecheckt" : "ausgecheckt"}`;
      Desk.set(club, names, v); rs.forEach((r) => Desk.keep.add(r.id)); Desk.last = { club, names, v, text }; note(text);
    };
    const reset = () => { Desk.keep.clear(); Desk.last = null; };
    const when = (r) => (!r.next ? (r.starts.some((x) => x.day == null) ? "nicht im Zeitplan" : "kein Start mehr") : r.next.day !== LIVE ? `${dayName(r.next.day)} ${clock(r.next.t.start)}` : html`<b class="num">${clock(r.next.t.start)}</b> ${r.wait < 1 ? "gleich" : `in ${mins(r.wait)}`}`);
    const row = (r, club) => html`<div class="ckr ${r.in ? "in" : r.wait <= URGENT ? "bad" : r.wait <= SOON ? "warn" : ""}" data-r=${r.id}><span class="grow"><b>${r.n}</b>${club ? html`<small>${r.club}</small>` : nothing}<span class="row wrap">${r.starts.map(({ e, s, t }) => { const n = s.people.filter((p) => p.in).length, of = s.people.length; return html`<span class="chip ${t?.status === "done" ? "past" : ""}" title="${catOf(e, s).title}, „${s.title}“">${catOf(e, s).short}${of > 1 ? html` <span class=${n < of ? "mis" : ""}>${n}/${of} da</span>` : nothing}</span>`; })}</span></span>
      <span class="ckt">${when(r)}</span><button class="btn ${r.in ? "" : "go"}" aria-pressed=${String(r.in)} aria-label="${r.n} ${r.in ? "auschecken" : "einchecken"}" @click=${on(() => put(r.club, [r], !r.in))}>${ico(r.in ? "check" : "plus")}${r.in ? (r.at ? clock(r.at) : "Da") : "Einchecken"}</button></div>`;
    const clubs = Map.groupBy(list, (r) => r.club), full = [...Map.groupBy(all, (r) => r.club).values()].filter((l) => l.every((r) => r.in)).length, nClubs = new Set(all.map((r) => r.club)).size;
    const block = ([club, rs]) => {
      const total = all.filter((r) => r.club === club), miss = rs.filter((r) => !r.in), part = rs.length < total.length, fee = FEES[club];
      return html`<section class="ckc" data-club=${club}><header><h3 class="grow">${club}</h3><span class="chip ${total.every((r) => r.in) ? "ok" : ""}">${total.filter((r) => r.in).length} von ${total.length} da</span>${fee ? html`<span class="chip bad">${fee} € offen</span>` : html`<span class="chip ok">bezahlt</span>`}
        ${miss.length > 1 ? html`<button class="btn small go" @click=${on(() => put(club, miss, true))}>${words.length && part ? "Angezeigte" : "Alle"} ${miss.length} einchecken</button>` : nothing}</header>${rs.map((r) => row(r))}</section>`;
    };
    return html`<div class="ckb"><form @submit=${on((ev) => { ev.preventDefault(); if (only && !only.in) { put(only.club, [only], true); Desk.find = ""; } })}><input class="tx" type="search" aria-label="Fahrende suchen" placeholder="Name, Verein, Kategorie oder Kür" autocomplete="off" .value=${Desk.find} @input=${on((ev) => { Desk.find = ev.target.value; reset(); })}></form>
        ${words.length ? html`<p class="small">${!list.length ? "Keine Treffer" : only ? (only.in ? `${only.n} ist schon eingecheckt` : `Enter checkt ${only.n} ein`) : `${list.length} Treffer unter allen Fahrenden`}</p>` : seg([["soon", `Startet bald ${soon.length}`], ["open", `Offen ${open.length}`], ["in", `Da ${lists.in.length}`], ["all", `Alle ${all.length}`]], Desk.show, (v) => { Desk.show = v; reset(); })}
        <div class="ckl" role="status">${Desk.last ? html`<b>${Desk.last.text}</b><button class="btn small" @click=${on(() => { const { club, names, v } = Desk.last; Desk.set(club, names, !v); note(`Rückgängig: ${Desk.last.text}`); Desk.last = null; })}>${ico("undo")}Rückgängig</button>` : html`<span class="small muted">${lists.in.length} von ${all.length} da, ${full} von ${nClubs} Vereinen vollständig</span>`}</div></div>
      ${!words.length && Desk.show === "soon" ? (list.length ? list.map((r) => row(r, true)) : html`<p class="muted">Alle, die in der nächsten Stunde starten, sind da.</p>`) : [...clubs].map(block)}`;
  };
}
