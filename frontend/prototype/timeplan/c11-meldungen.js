// 11: how every other team gets something announced, from a phone.
{
  const V = { me: ["orga", "checkin"], w: {} };
  C.meldungen = {
    n: 11, name: "Meldungen", q: "Can anyone send something to exactly the right teams in seconds, and see what happened to it?",
    f: [["11A", "Opens with what is still open for me; “Von mir” and “Alle” show the rest; settled ones stay, struck through"], ["11B", "Send as any of my roles or positions to any set of them. Food stalls need no role, they send as their position"], ["11C", "Change or withdraw a message after sending"], ["11D", "Status per recipient: open, planned by moderation, announced or done, with the time"], ["11E", "Gaps the system already knows (missing rider, song, judge) are one tap away; solving them settles the message"], ["11F", "Ready-made texts per role"]],
    view() {
      const w = V.w, me = V.me, g = gaps().filter((x) => me.includes(x.role) || me.includes("orga"));
      return html`${headBar("Meldungen")}<div class="page mel"><div style="margin-bottom:12px">${chips(teams(), (r) => me.includes(r), (r) => { if (!me.includes(r)) V.me = [...me, r]; else if (me.length > 1) V.me = me.filter((x) => x !== r); }, "Ich")}<small>In der echten App kommen deine Rollen aus deinem Konto und dem Schichtplan. Hier kannst du sie umschalten.</small></div>
        <div class="two"><section class="panel box">${stream(w, me, TPL[w.from ?? me[0]]?.() ?? [])}</section>
        <section class="panel"><h2>Hier fehlt noch etwas</h2>${g.map((x) => { const m = called(x.key); return html`<div class="gap"><b>${x.label}</b><small>${x.sub}</small><div class="row"><button class="btn small go" ?disabled=${!!m} @click=${on(() => { send({ from: me.includes(x.role) ? x.role : me.includes("orga") ? "orga" : me[0], to: ["mod"], text: x.text, prio: x.t - S.now < 45 ? "now" : "soon", key: x.key }); toast("Geht an die Moderation"); })}>${ico("mic")}${m ? (doneBy(m, "mod") ? `Angesagt ${clock(doneBy(m, "mod").t)}` : "Ist gemeldet") : "Ausrufen lassen"}</button><button class="btn small" @click=${on(() => solveGap(x))}>${ico("check")}${x.role === "musik" ? "Musik ist da" : "Ist da"}</button></div></div>`; })}${g.length ? nothing : html`<p class="muted">Für deine Rollen ist alles da.</p>`}</section></div></div>`;
    },
  };
}
