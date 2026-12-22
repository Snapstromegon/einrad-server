// PROTOTYPE, throwaway. Demo data, schedule engine and edits shared by all
// mockups. No backend, everything lives in memory. Times are minutes since midnight.

// ---------------------------------------------------------------- demo data
const FIRST = { m: ["Max", "Ben", "Noah", "Luca", "Emil", "Jan", "Tom", "Finn", "Oskar", "Theo", "Nils", "Paul"], w: ["Anna", "Mia", "Lea", "Emma", "Lina", "Clara", "Ida", "Frieda", "Greta", "Nele", "Romy", "Pia", "Jule", "Marie", "Lotte"] };
const LAST = ["Müller", "Schmidt", "Schneider", "Fischer", "Weber", "Meyer", "Wagner", "Becker", "Schulz", "Hoffmann", "Koch", "Bauer", "Richter", "Klein", "Wolf", "Neumann", "Schwarz"];
const CLUBS = ["RSV Musterstadt", "SV Beispielhausen", "TSV Neudorf", "1. EC Altenfeld", "Radfreunde Seeburg", "EV Lindental"];
const THEMES = ["Unter Wasser", "Nachtzug", "Zirkusluft", "Piratenbraut", "Schneegestöber", "Der letzte Tanz", "Stadt der Lichter", "Waldgeister", "Im Uhrwerk", "Sternenstaub", "Westwind", "Tango Nuevo", "Feuervogel", "Herbstlaub", "Raumstation", "Alte Meister", "Regenbogen", "Flaschenpost", "Kaleidoskop"];
const DISC = { em: "Einzel männlich", ew: "Einzel weiblich", p: "Paare", g: "Gruppen" };

let seq = 0;
const makeAct = (disc) => {
  const i = seq++;
  const first = (k) => (disc === "em" || (disc === "p" && k) ? FIRST.m : FIRST.w)[(i * 5 + k * 3) % (disc === "em" || (disc === "p" && k) ? 12 : 15)];
  const DESC = ["Eine Reise durch die Tiefsee, mit vielen Sprüngen im Mittelteil.", "Die erste Kür der Fahrerin auf einem großen Wettbewerb.", "Zur selbst geschnittenen Musik, mit drei Pirouetten am Schluss.", "Ruhiger Beginn, dann wird es schnell.", "Das Kostüm ist selbst genäht."];
  const name = (k) => `${first(k)} ${LAST[(i * 7 + k * 4) % LAST.length]}`;
  const club = CLUBS[(i * 5 + (i >> 2)) % CLUBS.length];
  return {
    id: `a${i}`, kind: "act", title: THEMES[(i * 4) % THEMES.length], club,
    riders: disc === "g" ? `${club} · ${5 + ((i * 3) % 9)} Fahrende` : disc === "p" ? `${name(0)} & ${name(1)}` : name(0),
    people: (disc === "g" ? [0, 1, 2, 3, 4] : disc === "p" ? [0, 1] : [0]).map((k) => ({ n: name(k), in: true })), desc: DESC[(i * 3) % DESC.length],
    song: 140 + ((i * 37) % 44) + (disc === "g" ? 115 : 0), // seconds
  };
};
const block = (id, title, disc, heat, n, warm, act, judge, extra = {}) => ({
  id, short: id, title, disc, heat, strand: "main", kind: "block", warm, act, judge,
  slots: Array.from({ length: n }, () => makeAct(disc)), ...extra,
});
const final = (id, title, disc, from, n, act, judge, extra) => ({
  id, short: `Finale ${id}`, title, disc, heat: `Finale ${id}`, strand: "main", kind: "block", final: true, warm: 10, act, judge,
  slots: Array.from({ length: n }, (_, i) => ({ id: `${id}-f${i + 1}`, kind: "finalist", title: `${i + 1}. Finalist (${from})`, club: "", riders: "steht nach dem Vorlauf fest", song: null })),
  ...extra,
});
const custom = (id, type, title, dur, extra = {}) => ({ id, short: title, type, title, strand: "main", kind: "custom", dur, slots: [], ...extra });

const initialPlan = () => {
  seq = 0;
  const entries = [
    custom("open", "show", "Eröffnung", 15, { fixed: 540, cues: [["video", -5, "Totale der vollen Halle"], ["foto", 2, "Einmarsch der Vereine"]], say: "Begrüßung, Grußwort, Hausordnung, Notausgänge." }),
    block("EMU11", "Einzel Männlich U11", "em", "JE EM", 1, 10, 3, 4, { jury: 1 }),
    block("EMU13", "Einzel Männlich U13", "em", "JE EM", 2, 0, 3, 4, { jury: 1 }),
    block("EMU15", "Einzel Männlich U15", "em", "JE EM", 2, 0, 3, 4, { jury: 1 }),
    block("EMU17", "Einzel Männlich U17", "em", "E EM 1", 3, 10, 3, 4, { jury: 1 }),
    block("EMU19", "Einzel Männlich U19", "em", "E EM 1", 1, 0, 3, 4, { jury: 1 }),
    block("EMU21", "Einzel Männlich U21", "em", "E EM 1", 0, 0, 3, 4, { jury: 1 }),
    block("EMU23", "Einzel Männlich U23", "em", "E EM 2", 1, 0, 3, 4, { jury: 1 }),
    block("EMU50", "Einzel Männlich U50", "em", "E EM 2", 1, 0, 3, 4, { jury: 1 }),
    custom("jw", "meeting", "Jurywechsel und Besprechung", 8, { internal: true }),
    block("EWU11", "Einzel Weiblich U11", "ew", "JE EW", 3, 10, 3, 4, { jury: 2, cues: [["foto", 10, "Jüngste Starterinnen, Porträt am Einlass"]] }),
    block("EWU13", "Einzel Weiblich U13", "ew", "JE EW", 5, 10, 3, 4, { jury: 2, cues: [["video", 12, "Highlight-Clip, Kamera 2 an die Bande"], ["social", 48, "Story: Kategorie U13 durch"]] }),
    block("EWU15", "Einzel Weiblich U15", "ew", "JE EW", 4, 10, 3, 4, { jury: 2, cues: [["foto", 11, "Kürfotos für die Siegerehrung"]] }),
    block("EWU17", "Einzel Weiblich U17", "ew", "E EW 1", 3, 10, 3, 4, { jury: 2 }),
    custom("lunch", "break", "Mittagspause", 45, { min: 30, earliest: 750, cues: [["social", 5, "Zwischenstand posten"]], say: "Küche hat bis 14 Uhr geöffnet. Bitte die Fahrfläche frei halten." }),
    block("PU11", "Paar U11", "p", "JE P", 2, 10, 3, 2, { jury: 1 }),
    block("PU13", "Paar U13", "p", "JE P", 2, 0, 3, 2, { jury: 1 }),
    block("PU15", "Paar U15", "p", "JE P", 3, 10, 3, 2, { jury: 1, cues: [["foto", 11, "Kürfotos für die Siegerehrung"]] }),
    block("P15+", "Paar 15 und älter", "p", "E P", 2, 0, 3, 2, { jury: 1 }),
    custom("buf1", "buffer", "Puffer", 12, { min: 0 }),
    final("E EM", "Finale Expert Einzel Männlich (U17 und älter)", "em", "E EM 1", 5, 3, 6, { fixed: 940, fixedWhy: "Livestream beginnt", jury: 2, links: [{ from: "EMU50", lag: 60, why: "Platzierung und Finalbesprechung" }], cues: [["stream", -5, "Livestream auf Sendung, Bauchbinde Finale"], ["video", 10, "Kamera 1 folgt, Kamera 2 Totale"], ["foto", 50, "Zieljubel am Ausgang"]], say: "Jetzt live auch im Stream: das Finale der Männer." }),
    final("JE EW", "Finale Junior Expert Einzel Weiblich (U11–U15)", "ew", "JE EW", 5, 3, 4, { jury: 1, links: [{ from: "EWU15", lag: 60, why: "Platzierung und Finalbesprechung" }], cues: [["video", 10, "Kamera 1 folgt, Kamera 2 Totale"]] }),
    block("KGU15", "Kleingruppe Junior Expert (U15)", "g", "KGU15", 2, 10, 5, 3, { jury: 2 }),
    block("KG15+", "Kleingruppe Expert (15+)", "g", "KG15+", 3, 10, 5, 3, { jury: 2, cues: [["foto", 11, "Gruppenbild direkt nach der Kür"]] }),
    block("GG15+", "Großgruppe Expert (15+)", "g", "GG15+", 2, 10, 5, 3, { jury: 2, cues: [["video", 9, "Beide Kameras Totale"]] }),
    custom("buf2", "buffer", "Puffer", 10, { min: 0 }),
    custom("award", "award", "Siegerehrung Einzel", 25, { min: 20, fixed: 1145, fixedWhy: "Ehrengäste kommen", links: [{ from: "GG15+", lag: 10, why: "Auswertung" }], cues: [["foto", -5, "Podest einleuchten"], ["foto", 0, "Alle Podien, Hochformat"], ["stream", 0, "Livestream Siegerehrung"]], say: "Reihenfolge: Einzel, Paare, Gruppen. Pokale übergibt der Verband." }),

    custom("award2", "award", "Siegerehrung Paare und Gruppen", 20, { min: 15 }),

    custom("w0", "openwarm", "Offenes Einfahren: Einzel männlich", 45, { strand: "warm", earliest: 485, disc: "em" }),
    custom("w1", "openwarm", "Offenes Einfahren: Einzel weiblich", 50, { strand: "warm", disc: "ew", anchor: { to: "EWU11", lead: 10 } }),
    custom("w2", "clubwarm", "EV Lindental", 20, { strand: "warm", disc: "ew", club: "EV Lindental", earliest: 690 }),
    custom("w3", "closed", "Halle gesperrt: Reinigung", 20, { strand: "warm", earliest: 770, internal: true }),
    custom("w4", "openwarm", "Offenes Einfahren: Paare", 35, { strand: "warm", disc: "p", anchor: { to: "PU11", lead: 10 } }),
    custom("w8", "clubwarm", "TSV Neudorf", 20, { strand: "warm", disc: "p", club: "TSV Neudorf", earliest: 890 }),
    custom("w5", "openwarm", "Offenes Einfahren: Finale Männer", 30, { strand: "warm", disc: "em", anchor: { to: "E EM", lead: 10 } }),

    custom("s0", "meeting", "Jurybesprechung", 20, { strand: "side", earliest: 505, internal: true, place: "Lehrerzimmer" }),
    custom("s1", "meeting", "Musik: letzte Abgabe Finalmusik", 10, { strand: "side", earliest: 780, internal: true, place: "Regie" }),
    custom("s2", "press", "Interview mit der Lokalzeitung", 15, { strand: "side", earliest: 815, place: "Foyer" }),
    custom("s3", "meeting", "Finalbesprechung der Jury", 15, { strand: "side", internal: true, anchor: { to: "E EM", lead: 5 }, place: "Lehrerzimmer" }),
    custom("s4", "meeting", "Medaillen und Pokale bereitstellen", 20, { strand: "side", internal: true, anchor: { to: "award", lead: 10 }, place: "Podest" }),
  ];
  const act = (cat, i) => entries.find((e) => e.id === cat).slots[i];
  const slotFor = (id, a, lead) => custom(id, "clubwarm", a.club, 15, { strand: "warm", disc: "g", club: a.club, forAct: a.id, anchor: { to: a.id, lead } });
  entries.push(slotFor("w6", act("KG15+", 0), 20), slotFor("w7", act("GG15+", 0), 15));
  // Things that still need someone: riders not checked in, songs not handed in, one rider with two starts.
  act("EWU15", 1).people[0].in = false; act("EWU17", 2).people[0].in = false; act("PU15", 0).people[1].in = false;
  act("EWU17", 1).song = null; act("KG15+", 1).song = null;
  const twice = act("PU13", 0), solo = act("EWU13", 1);
  Object.assign(twice, { club: solo.club, people: [{ ...solo.people[0] }, twice.people[1]] }); twice.riders = twice.people.map((p) => p.n).join(" & ");
  joinBlocks({ entries, markers: [] }, ["PU13", "PU15", "P15+"]);
  // U13 and U15 warm up together, 15+ joins later and gets its own few minutes.
  entries.find((e) => e.members).extraWarm = [{ cats: ["P15+"], min: 4 }];
  const shift = (id, strand, title, from, to, who, need = who.length) => custom(id, "shift", title, to - from, { strand, earliest: from, internal: true, who, need });
  entries.push(
    custom("x1", "show", "Vereinsfotos an der Bande", 25, { strand: "par", earliest: 825 }),
    custom("x2", "meeting", "Technikcheck Livestream", 20, { strand: "par", internal: true, anchor: { to: "E EM", lead: 15 } }),
    shift("k7", "checkin", "Vormittag", 510, 780, ["p7", "p12"]), shift("k8", "checkin", "Nachmittag", 780, 1020, ["p9"], 2),
    shift("k9", "musik", "Vormittag", 540, 840, ["p10"]), shift("k10", "musik", "Nachmittag", 840, 1170, [], 1),
    shift("k11", "ansage", "Ganzer Tag", 540, 1170, ["p13"]), shift("k12", "foto", "Ganzer Tag", 540, 1170, ["p11"]),
    shift("k1", "grill", "Aufbau und Frühschicht", 600, 840, ["p1", "p2"]), shift("k2", "grill", "Spätschicht", 960, 1170, ["p3", "p4"]),
    shift("k3", "waffel", "Frühschicht", 540, 780, ["p5"]), shift("k4", "waffel", "Spätschicht", 780, 1080, ["p6"], 2),
    shift("k5", "einlass", "Schicht 1", 510, 780, ["p14", "p8"]), shift("k6", "einlass", "Schicht 2", 780, 1140, ["p15"]));
  const markers = entries.flatMap((e) => e.members ?? [e]).flatMap((e) => (e.cues ?? []).map(([kind, off, text], i) => ({ id: `${e.id}-c${i}`, kind, text, to: e.id, off })));
  entries.flatMap((e) => [e, ...(e.members ?? [])]).forEach((e) => delete e.cues);
  markers.push({ id: "m1", kind: "frist", text: "Grill schließt", t: 840 }, { id: "m2", kind: "note", text: "Podest aufbauen", to: "award", off: -25 });
  return {
    markers,
    pool: [], out: [], loose: [{ title: "Flaschenpost", who: "Kleingruppe des EV Lindental", why: "nur 2 Fahrende, eine Gruppe braucht 3" }],
    awardOrder: [9, 8, 7, 6, 5, 4, 3, 2, 1], // the order places are called in, the same for every ceremony
    halls: [{ id: "h1", name: "Haupthalle" }, { id: "h2", name: "Einfahrhalle" }, { id: "h3", name: "Nebenräume" }, { id: "h4", name: "Schichtplan" }],
    // Rows of the plan. "main" is the one that runs by "Weiter"; all others run by the clock.
    strands: [
      { id: "main", hall: "h1", kind: "main", name: "Wettkampf", close: 1215 },
      { id: "par", hall: "h1", kind: "free", name: "Parallel dazu" },
      { id: "warm", hall: "h2", kind: "warm", name: "Training" },
      { id: "side", hall: "h3", kind: "free", name: "Orga und Presse", internal: true },
      // Rows of kind "shift" are positions: where people work, and which roles that work needs.
      { id: "checkin", hall: "h4", kind: "shift", name: "Check-in", internal: true, roles: ["checkin"] },
      { id: "musik", hall: "h4", kind: "shift", name: "Musikregie", internal: true, roles: ["musik"] },
      { id: "ansage", hall: "h4", kind: "shift", name: "Ansage", internal: true, roles: ["mod"] },
      { id: "foto", hall: "h4", kind: "shift", name: "Fotos", internal: true, roles: ["medien"] },
      { id: "grill", hall: "h4", kind: "shift", name: "Grillwagen", internal: true, roles: [] },
      { id: "waffel", hall: "h4", kind: "shift", name: "Waffelwagen", internal: true, roles: [] },
      { id: "einlass", hall: "h4", kind: "shift", name: "Einlass", internal: true, roles: [] },
    ],
    // The helper list. With `user` it is an account and gets roles; without it is only a name.
    people: [
      ["p1", "Max Müller", true, ["orga"]], ["p2", "Lea Fischer", true], ["p3", "Jan Weber"], ["p4", "Mia Koch", true], ["p5", "Ida Wolf", true], ["p6", "Paul Klein"], ["p7", "Greta Bauer", true], ["p8", "Tom Schulz"],
      ["p9", "Nele Richter"], ["p10", "Hanna Vogt", true], ["p11", "Felix Brandt", true], ["p12", "Helfer SV Beispielhausen"], ["p13", "Clara Lorenz", true, ["jury"]], ["p14", "Erik Sommer"], ["p15", "Mara Engel", true], ["p16", "Helfer TSV Neudorf"],
    ].map(([id, name, user = false, roles = []]) => ({ id, name, user, roles })),
    // One-off jobs, at a clock time or tied to an entry like markers.
    tasks: [
      { id: "t1", title: "Wechselgeld zählen", pos: "waffel", who: [], t: 540, done: { t: 536, by: "Ida Wolf" } },
      { id: "t2", title: "Startnummern der Gruppen herauslegen", pos: "checkin", who: [], to: "KGU15", off: -90, done: null },
      { id: "t3", title: "Medaillen und Podest bereitstellen", pos: null, who: ["p8", "p1"], to: "award", off: -25, done: null },
      { id: "t4", title: "Akkus tauschen", pos: "foto", who: [], t: 780, done: null },
      { id: "t5", title: "Grill reinigen und abschließen", pos: "grill", who: [], t: 1170, done: null },
      { id: "t6", title: "Rückgabe der Startkarten prüfen", pos: "checkin", who: ["p2"], t: 700, done: null },
    ],
    // Devices that belong to a position, not to a person.
    devices: [
      { id: "d1", name: "Check-in 1", place: "Foyer", group: "Check-in", pos: "checkin", by: "p7", seen: null, locked: false, note: "Clubs ohne Startkarten bitte an den Infotisch schicken.", log: [{ t: 512, text: "Gekoppelt von Max Müller" }, { t: 514, text: "Greta Bauer hat übernommen" }] },
      { id: "d4", name: "Check-in 2", place: "Foyer", group: "Check-in", pos: "checkin", by: "p12", seen: null, locked: false, note: "", log: [{ t: 516, text: "Gekoppelt von Greta Bauer" }] },
      { id: "d2", name: "Musik-Laptop", place: "Regie", group: "Regie", pos: "musik", by: "p10", seen: null, locked: false, note: "", log: [{ t: 535, text: "Gekoppelt von Max Müller" }] },
      { id: "d5", name: "Moderations-Tablet", place: "Regie", group: "Regie", pos: "ansage", by: "p13", seen: null, locked: false, note: "", log: [{ t: 538, text: "Gekoppelt von Max Müller" }] },
      { id: "d3", name: "Grill-Tablet", place: "Außenbereich", group: "Verpflegung", pos: "grill", by: null, seen: 691, locked: false, note: "", log: [{ t: 602, text: "Gekoppelt von Max Müller" }] },
      { id: "d6", name: "Infotafel Foyer", place: "Foyer", group: "Infotafeln", pos: "info", by: null, seen: null, locked: false, note: "", log: [{ t: 520, text: "Gekoppelt von Hanna Vogt" }] },
      { id: "d7", name: "Infotafel Einfahrhalle", place: "Einfahrhalle", group: "Infotafeln", pos: "info", by: null, seen: null, locked: false, note: "", log: [{ t: 524, text: "Gekoppelt von Hanna Vogt" }] },
      { id: "d8", name: "Player am Mischpult", place: "Regie", group: "Musik-Player", pos: "player", audio: true, by: null, seen: null, locked: false, note: "", log: [{ t: 536, text: "Gekoppelt von Hanna Vogt" }] },
      { id: "d11", name: "Leinwand Haupthalle", place: "Haupthalle", group: "Musik-Player", pos: "player", audio: true, screen: true, by: null, seen: null, locked: false, note: "", log: [{ t: 538, text: "Gekoppelt von Hanna Vogt" }] },
      { id: "d9", name: "Ersatz-Tablet", place: "Regie", group: "Musik-Player", pos: "player", by: null, seen: null, locked: false, note: "", log: [{ t: 540, text: "Gekoppelt von Hanna Vogt" }] },
      { id: "d10", name: "Alter Laptop", place: "Einfahrhalle", group: "Musik-Player", pos: "player", audio: true, by: null, seen: 655, locked: false, note: "", log: [{ t: 541, text: "Gekoppelt von Hanna Vogt" }] },
    ],
    entries,
  };
};

/** What all days of the event have in common: the same objects in every plan. `pool`: categories and finals without a place in the timeplan, `out`: withdrawn acts, `loose`: acts that fit no category. */
const shared = ({ halls, strands, people, devices, awardOrder, pool, out, loose }) => ({ halls, strands, people, devices, awardOrder, pool, out, loose });
/** The days around the simulated Saturday. Halls and rows are the same objects on every day. */
const eventPlans = () => {
  const sat = initialPlan(), day = (entries) => ({ ...shared(sat), tasks: [], markers: [], entries });
  const at = (strand, earliest, x = {}) => ({ strand, earliest, ...x });
  const fri = day([
    custom("f1", "meeting", "Aufbau Fahrfläche und Technik", 300, { internal: true }),
    custom("f2", "meeting", "Musikprobe und Tonabnahme", 45, { internal: true }),
    custom("f3", "break", "Pause", 45, { min: 20 }),
    block("EMU9", "Einzel Männlich U9", "em", "JE EM", 2, 10, 2, 4, { jury: 1, earliest: 900 }),
    block("EWU9", "Einzel Weiblich U9", "ew", "JE EW", 4, 10, 2, 4, { jury: 1 }),
    custom("f3a", "award", "Siegerehrung U9", 10),
    custom("f4", "show", "Freies Training auf der Wettkampffläche", 80),
    custom("f5", "openwarm", "Offenes Einfahren: alle Vereine", 180, at("warm", 840)),
    custom("f6", "meeting", "Check-in geöffnet", 240, at("side", 840, { place: "Foyer" })),
    custom("f7", "meeting", "Besprechung mit den Vereinen", 30, at("side", 1110, { place: "Lehrerzimmer" })),
    custom("f8", "shift", "Aufbau", 120, at("grill", 960, { internal: true, who: ["p1", "p3"], need: 3 })),
  ]);
  const sun = day([
    custom("u1", "show", "Begrüßung zum Finaltag", 10, { fixed: 540 }),
    block("KGA", "Kleingruppe Anfänger", "g", "KGA", 2, 10, 5, 3, { jury: 1 }),
    block("GGA", "Großgruppe Anfänger", "g", "GGA", 3, 10, 5, 3, { jury: 1 }),
    final("E EW", "Finale Expert Einzel Weiblich (U17 und älter)", "ew", "E EW 1", 5, 3, 6, { jury: 2, links: [{ from: "EWU17", lag: 60, why: "Platzierung" }] }),
    custom("u2a", "award", "Siegerehrung Gruppen", 15),
    custom("u2", "break", "Mittagspause", 45, { min: 30 }),
    final("E P", "Finale Expert Paar", "p", "E P", 4, 3, 6, { jury: 1, links: [{ from: "PU13", lag: 60, why: "Platzierung" }] }),
    custom("u3", "award", "Große Siegerehrung", 60, { fixed: 840, min: 45 }),
    custom("u3a", "award", "Gesamtwertung der Vereine", 20),
    custom("u4", "meeting", "Abbau", 150, { internal: true }),
    custom("u5", "openwarm", "Offenes Einfahren: Gruppen", 50, { strand: "warm", disc: "g", anchor: { to: "KGA", lead: 5 } }),
    custom("u6", "openwarm", "Offenes Einfahren: Finalistinnen", 30, { strand: "warm", disc: "ew", anchor: { to: "E EW", lead: 10 } }),
    custom("u7", "shift", "Tagesschicht", 300, at("waffel", 540, { internal: true, who: ["p5", "p6"], need: 2 })),
    custom("u8", "shift", "Tagesschicht", 330, at("einlass", 510, { internal: true, who: ["p8"], need: 1 })),
    custom("u9", "shift", "Vormittag", 330, at("checkin", 510, { internal: true, who: [], need: 2 })),
  ]);
  // The group final takes the acts of its heat directly, because the preliminary round is skipped.
  sat.pool.push(block("EWU23", "Einzel Weiblich U23", "ew", "E EW 2", 2, 10, 3, 4, { jury: 2 }), block("EW30+", "Einzel Weiblich 30 und älter", "ew", "E EW 2", 1, 0, 3, 4, { jury: 2 }), final("E KG", "Finale Expert Kleingruppe", "g", "KG15+", 0, 5, 3, { jury: 2, skip: "KG15+" }));
  // A confirmed video qualification: the act runs last in its category and is played back.
  const u13 = sat.entries.find((e) => e.id === "EWU13").slots.at(-1); u13.video = true; u13.desc = "Videokür: Der Verband hat das Video zugelassen.";
  const plan = (d, id, list) => { d.entries.find((e) => e.id === id).awards = list.map(([cat, title, n, music, acts]) => ({ id: `aw-${cat}`, cat, title, places: Array.from({ length: n }, (_, i) => ({ id: `aw-${cat}-${i + 1}`, p: i + 1, music: i < music, act: acts?.[i] == null ? null : sat.entries.find((e) => e.id === cat).slots[acts[i]].id })) })); };
  plan(sat, "award", [["EMU13", "Einzel Männlich U13", 2, 1, [1, 0]], ["EMU17", "Einzel Männlich U17", 3, 3, [2, 0, 1]], ["EWU11", "Einzel Weiblich U11", 3, 3, [1, 2, 0]], ["EWU13", "Einzel Weiblich U13", 3, 3]]);
  plan(sat, "award2", [["PU15", "Paar U15", 3, 3], ["GG15+", "Großgruppe Expert (15+)", 2, 2]]);
  plan(sun, "u2a", [["KGA", "Kleingruppe Anfänger", 2, 2], ["GGA", "Großgruppe Anfänger", 3, 3]]);
  plan(sun, "u3", [["E EW", "Finale Expert Einzel Weiblich (U17 und älter)", 3, 3]]);
  // Check-in counts per rider, not per start. Most who only start on Sunday, or are not planned yet, still have to come.
  const starts = (list) => list.flatMap((e) => e.slots.filter((s) => s.people)).flatMap((s) => s.people.map((q) => [`${s.club}|${q.n}`, q])), now = starts([...fri.entries, ...sat.entries]), later = starts([...sun.entries, ...sat.pool]);
  const out = new Set(now.filter(([, q]) => !q.in).map(([k]) => k)), here = new Set(now.map(([k]) => k));
  for (const [k, q] of [...now, ...later]) q.in = here.has(k) && !out.has(k);
  return [fri, sat, sun];
};

// ------------------------------------------------------------------- engine
const DAY0 = 480, DAY1 = 1230;
/** The category an act runs in: its part of a double jury, its own one when it starts as a guest, or the block's. */
const catOf = (e, s) => (s.cat && e.members?.find((m) => m.id === s.cat)) || s.own || e;
/**
 * Start order of a double jury. Two tables take turns; a table whose category
 * is through takes the next waiting one: ABABAB, or ABABCBC with three.
 */
const interleave = (members, slots) => {
  const queue = members.map((m) => slots.filter((s) => s.cat === m.id)).filter((q) => q.length), tables = [[], []], out = [];
  for (let t = 0; queue.length || tables.some((q) => q.length); t ^= 1) {
    if (!tables[t].length && queue.length) tables[t] = queue.shift();
    if (tables[t].length) out.push(Object.assign(tables[t].shift(), { table: t }));
  }
  // A break stays behind the act it followed.
  slots.forEach((s, i) => { if (s.kind === "break") out.splice(i ? out.indexOf(slots[i - 1]) + 1 : 0, 0, s); });
  return out;
};
/** What a group takes from its categories. It has no name of its own; lists show the categories. */
const groupOf = (members) => {
  const titles = members.map((m) => m.title);
  return { members, short: members.map((m) => m.short).join(" + "), title: `${titles.slice(0, -1).join(", ")} und ${titles.at(-1)}`, disc: new Set(members.map((m) => m.disc)).size === 1 ? members[0].disc : "none" };
};
/** Links start blocks into one double jury at the place of the first. The group has its own id, every category keeps its one. */
const joinBlocks = (p, ids) => {
  const { entries } = p, parts = entries.filter((e) => ids.includes(e.id)), at = entries.indexOf(parts[0]), id = `dj${++newId}`;
  const members = parts.flatMap((e) => e.members ?? [(({ slots, ...m }) => m)(e)]);
  const slots = parts.flatMap((e) => e.slots.map((s) => (s.kind === "break" ? s : Object.assign(s, { cat: s.cat ?? e.id }))));
  entries.splice(at, 1, {
    ...parts[0], ...groupOf(members), id, heat: null, slots: interleave(members, slots),
    warm: Math.max(...parts.map((e) => e.warm)), overlap: parts.some((e) => e.overlap), extraWarm: parts.flatMap((e) => e.extraWarm ?? []), links: parts.flatMap((e) => e.links ?? []),
  });
  for (const e of parts.slice(1)) entries.splice(entries.indexOf(e), 1);
  for (const e of parts) if (e.members) repoint(p, e.id, id);
  return id;
};
/** Markers, links and tied slots follow when a group's id goes away. */
const repoint = (p, from, to) => {
  for (const m of p.markers) if (m.to === from) m.to = to;
  for (const e of p.entries) { if (e.anchor?.to === from) e.anchor.to = to; e.links?.forEach((l) => { if (l.from === from) l.from = to; }); }
};
const bare = ({ cat, table, ...s }) => s;
/** What hangs on something that leaves the plan keeps its current time. */
const loosen = (p, ids) => {
  for (const m of p.markers) if (ids.includes(m.to)) { m.t = Math.round(markT(m)); delete m.to; }
  for (const e of p.entries) if (ids.includes(e.anchor?.to)) { e.earliest = Math.round(S.T[e.id].start); delete e.anchor; }
};
/** Acts back into the block of their own category, planned or not. False when that block is already over. */
const goHome = (p, slots) => {
  const blocks = [...S.days.flatMap((d) => d.plan.entries), ...p.pool], homes = slots.map((s) => blocks.find((b) => b.id === s.own.id || b.members?.some((m) => m.id === s.own.id)));
  if (homes.some((b) => !b || S.days.some((d) => d.prog[b.id]?.e != null))) return false;
  slots.forEach(({ own, ...s }, i) => { const b = homes[i]; if (b.members) b.slots = interleave(b.members, [...b.slots, { ...bare(s), cat: own.id }]); else b.slots.push(s); });
};
const ownOf = ({ short, title, act, judge, disc, id }) => ({ short, title, act, judge, disc, id });
/** Takes a category out of its double jury, to stand right behind it. Any other entry is returned as it is. */
const detach = (p, id) => {
  const e = p.entries.find((x) => x.id === id || x.members?.some((m) => m.id === id));
  if (e.id === id) return e;
  const m = e.members.find((x) => x.id === id), rest = e.members.filter((x) => x !== m), i = p.entries.indexOf(e);
  const out = { ...m, warm: m.warm || e.warm, fixed: null, earliest: null, slots: e.slots.filter((s) => s.cat === id).map(bare) };
  e.slots = e.slots.filter((s) => s.cat !== id);
  const links = (e.links ?? []).filter((l) => !m.links?.some((x) => x.from === l.from));
  if (rest.length > 1) {
    e.slots = interleave(rest, e.slots);
    const first = e.slots.find(isStart).cat;
    Object.assign(e, groupOf(rest), { links, extraWarm: (e.extraWarm ?? []).map((g) => ({ ...g, cats: g.cats.filter((c) => c !== id && c !== first) })).filter((g) => g.cats.length) });
  } else {
    p.entries[i] = { ...rest[0], warm: e.warm, fixed: e.fixed, earliest: e.earliest, links, slots: e.slots.map(bare) };
    repoint(p, e.id, rest[0].id);
  }
  p.entries.splice(i + 1, 0, out);
  return out;
};
/** A later warm-up of a double jury: runs right before the first act of its categories. */
const warmKey = (e, g) => `${e.id}~${g.cats[0]}`;
const isStart = (s) => s.kind !== "break";
const isEmpty = (e) => e.kind === "block" && !e.slots.some(isStart);
const strandOf = (plan, id) => plan.entries.filter((e) => e.strand === id);

/** Same rule as src/timeplan.rs: a block with warm-up 0 shares the one before. */
const warmups = (entries) => {
  let pending = 0;
  return new Map(entries.map((e) => {
    if (e.kind !== "block") return (pending = 0), [e.id, 0];
    if (isEmpty(e)) return (pending = e.warm || pending), [e.id, 0];
    const w = e.warm || pending;
    pending = 0;
    return [e.id, w];
  }));
};

/**
 * Times of every entry and slot. With `prog` and `now` it is the live
 * prediction (Ist), without them the pure plan. `base` (the published plan)
 * lets buffers shrink by the delay that reaches them.
 */
const compute = (plan, prog = {}, now = -Infinity, base = null) => {
  let T = {};
  // Links and anchors point across halls, so run to a fixed point.
  for (let pass = 0, before = ""; pass < 5; pass++) {
    const N = {};
    const at = (id) => N[id] ?? T[id];
    for (const strand of plan.strands) {
      const list = strandOf(plan, strand.id);
      const warm = warmups(list);
      let cursor = DAY0, prev = null;
      for (const e of list) {
        const p = prog[e.id] ?? {};
        const free = cursor;
        let start = strand.id === "main" ? cursor : DAY0, cause = prev ? { type: "prev", id: prev } : { type: "first" };
        const atLeast = (t, c) => { if (t > start) { start = t; cause = c; } };
        if (e.earliest != null) atLeast(e.earliest, { type: "earliest" });
        for (const l of e.links ?? []) if (at(l.from)) atLeast(at(l.from).end + l.lag, { type: "link", id: l.from });
        const ready = start;
        if (e.fixed != null) atLeast(e.fixed, { type: "fixed" });
        if (e.anchor && at(e.anchor.to)) { start = at(e.anchor.to).start - e.anchor.lead - e.dur; cause = { type: "anchor", id: e.anchor.to }; }
        if (strand.id !== "main" && start === DAY0 && !e.anchor && e.earliest == null) start = cursor;
        if (p.s != null) start = p.s;
        else if (strand.id === "main") start = Math.max(start, now);
        const r = { start, cause, free, ready, warm: warm.get(e.id), late: e.fixed != null ? Math.max(0, start - e.fixed) : 0 };
        let t = start + r.warm;
        if (e.kind === "block") {
          if (isEmpty(e)) t = start;
          let last = t;
          const warmed = new Set();
          // Warm-ups one after another at the start, each category on its own.
          if (!isEmpty(e)) for (const g of e.extraWarm ?? []) if (g.first) { N[warmKey(e, g)] = { start: t, end: t + g.min }; warmed.add(g); t += g.min; }
          r.warmEnd = t;
          const free = [0, 0]; // when each table has finished judging
          if (!isEmpty(e)) for (const s of e.slots) {
            const q = prog[s.id] ?? {}, c = catOf(e, s);
            const g = s.cat && e.extraWarm?.find((x) => x.cats.includes(s.cat) && !warmed.has(x)), lead = g ? g.min : 0;
            const from = q.s ?? Math.max(t + lead, now, e.overlap && s.kind !== "break" ? free[s.table ?? 0] : 0);
            const len = s.kind === "break" ? s.dur : c.act;
            if (g) { warmed.add(g); N[warmKey(e, g)] = { start: Math.max(t, from - lead), end: from }; }
            const actEnd = q.e ?? Math.max(from + len, q.s != null ? now : 0);
            const end = actEnd + (s.kind === "break" ? 0 : c.judge);
            N[s.id] = { start: from, actEnd, end, status: q.s == null ? "planned" : q.e == null ? "run" : now < end ? "judge" : "done" };
            // Overlapping: the other table's act follows after a minute to change over.
            if (e.overlap && s.kind !== "break") { free[s.table ?? 0] = end; t = actEnd + 1; } else t = end;
            last = Math.max(last, end);
          }
          r.end = last;
          for (const m of e.members ?? []) {
            const own = e.slots.filter((s) => s.cat === m.id).map((s) => N[s.id]);
            const g = e.extraWarm?.find((x) => x.cats.includes(m.id)), w = g ? N[warmKey(e, g)] : { start, end: start + r.warm };
            if (own.length) N[m.id] = { start: w.start, warm: w.end - w.start, end: Math.max(...own.map((q) => q.end)), status: own.every((q) => q.status === "done") ? "done" : p.s != null && w.start <= now ? "run" : "planned", late: 0, cause: { type: "prev" } };
          }
          r.status = p.e != null && p.e <= now ? "done" : p.s != null ? "run" : "planned";
        } else {
          let dur = e.dur;
          if (e.type === "buffer" && base?.[e.id]) dur = Math.max(e.min, Math.min(dur, dur - (start - base[e.id].start)));
          r.end = p.e ?? Math.max(start + dur, p.s != null ? now : 0);
          r.status = p.e != null ? "done" : p.s != null ? "run" : "planned";
        }
        N[e.id] = r;
        cursor = strand.id === "main" ? r.end : Math.max(cursor, r.end);
        if (!isEmpty(e)) prev = e.id;
      }
    }
    T = N;
    const key = JSON.stringify(T);
    if (key === before) break;
    before = key;
  }
  return T;
};

/** Minutes each main entry can slip before a fixed point or closing time breaks. */
const slackOf = (plan, T) => {
  const main = strandOf(plan, "main"), out = {};
  if (!main.length) return out;
  let room = plan.strands[0].close - T[main.at(-1).id].end, nextStart = T[main.at(-1).id].end;
  for (const e of [...main].reverse()) {
    const t = T[e.id];
    room = Math.max(0, room + Math.max(0, nextStart - t.end) + (e.type === "buffer" ? t.end - t.start - e.min : 0));
    out[e.id] = Math.round(room);
    if (e.fixed != null) room = 0;
    nextStart = t.start;
  }
  return out;
};

/** Problems of the whole event, not of one day; the same ones today's timeplan counts. */
const eventWarnings = () => {
  const { pool, loose } = S.plan, heats = {};
  S.days.forEach((d, i) => d.plan.entries.forEach((e) => { if (e.kind === "block" && !e.final) for (const c of e.members ?? [e]) if (c.heat && !isEmpty(e)) (heats[c.heat] ??= new Set()).add(i); }));
  return [
    ...pool.filter((e) => e.skip).map((e) => `${e.skip}: Der Vorlauf entfällt, aber „${e.title}“ ist nicht im Zeitplan. Die Küren starten weiter in ihrer Kategorie.`),
    ...Object.entries(heats).filter(([, days]) => days.size > 1).map(([h, days]) => `Vorlaufklasse ${h} läuft an mehreren Tagen: ${[...days].map(dayName).join(", ")}. Ihre Küren sollten am selben Tag gewertet werden.`),
    ...loose.map((a) => `„${a.title}“, ${a.who}, passt in keine Kategorie und wird nie aufgerufen: ${a.why}.`),
  ];
};

/** Everything that needs a human: [{level, id, text}]. */
const conflictsOf = (plan, T, day = S.day) => {
  const out = [], add = (level, id, text) => out.push({ level, id, text });
  const byId = Object.fromEntries(plan.entries.flatMap((e) => [[e.id, e], ...(e.members ?? []).map((m) => [m.id, e])]));
  for (const e of plan.entries) {
    const t = T[e.id];
    if (t.status === "done") continue;
    if (t.late >= 1) add("bad", e.id, `${e.title}: Fixzeit ${clock(e.fixed)} wird um ${mins(t.late)} verpasst`);
    const on = e.anchor && !T[e.anchor.to] ? dayOf(e.anchor.to) : null;
    if (on != null) add("bad", e.id, on < 0 ? `${e.title}: Bezugspunkt fehlt` : `${e.title}: der gekoppelte Start liegt am ${dayName(on)}`);
  }
  const main = strandOf(plan, "main"), last = main.length ? T[main.at(-1).id].end : 0;
  if (last > plan.strands[0].close) add("bad", main.at(-1).id, `Haupthalle schließt ${clock(plan.strands[0].close)}, Ende laut Prognose ${clock(last)}`);
  const warm = strandOf(plan, "warm").filter((e) => T[e.id].status !== "done").sort((a, b) => T[a.id].start - T[b.id].start);
  warm.forEach((e, i) => {
    const t = T[e.id], n = warm[i + 1];
    if (n && T[n.id].start < t.end - 0.5) add("warn", n.id, `Einfahrhalle doppelt belegt ab ${clock(T[n.id].start)}: ${e.title} und ${n.title}`);
    if (e.club) for (const b of main) for (const s of b.slots) {
      if (s.club === e.club && T[s.id].start < t.end && T[s.id].actEnd > t.start) add("warn", e.id, `${e.club} fährt um ${clock(T[s.id].start)} selbst (${catOf(b, s).short}), während ihr Slot läuft`);
    }
  });
  for (const e of main) for (const l of e.links ?? []) if (!byId[l.from]) {
    const on = dayOf(l.from);
    if (on < 0) add("warn", e.id, `${e.title} braucht ${l.from}, das ${plan.pool.some((x) => x.id === l.from) ? "nicht im Zeitplan ist" : "fehlt"}`);
    else if (on > day) add("bad", e.id, `${e.title} braucht ${l.from}, das erst am ${dayName(on)} läuft`);
  }
  const shifts = plan.entries.filter((e) => e.who && T[e.id].status !== "done");
  shifts.forEach((e, i) => shifts.slice(i + 1).forEach((o) => {
    if (T[o.id].start < T[e.id].end - 0.5 && T[e.id].start < T[o.id].end - 0.5) for (const n of e.who) if (o.who.includes(n)) add("warn", o.id, `${personOf(n)?.name} ist doppelt eingeteilt: ${e.title} und ${o.title}, ab ${clock(Math.max(T[e.id].start, T[o.id].start))}`);
  }));
  return out;
};

const personOf = (id) => S.plan.people.find((p) => p.id === id);
const missing = (e) => Math.max(0, (e.need ?? 0) - e.who.length);
const whoText = (e) => [...e.who.map((id) => personOf(id)?.name), ...(missing(e) ? [`${missing(e)} offen`] : [])].join(", ");
/** Everybody's work on all days: one row per person and shift or job. Roles follow from the position. */
const duties = () => S.days.flatMap(({ plan }, day) => {
  const T = day === S.day ? S.T : timesOf(day), row = (id) => plan.strands.find((s) => s.id === id);
  return [
    ...plan.entries.filter((e) => e.who).flatMap((e) => e.who.map((pid) => ({ pid, day, id: e.id, row: row(e.strand), title: e.title, from: T[e.id].start, to: T[e.id].end }))),
    ...plan.tasks.flatMap((k) => { const t = k.to && T[k.to] ? T[k.to].start + k.off : k.t; return k.who.map((pid) => ({ pid, day, id: k.id, job: true, row: row(k.pos), title: k.title, from: t, to: t })); }),
  ];
});
/** Fixed roles plus those of every position someone is assigned to. They hold as long as the assignment does. */
const rolesOf = (p) => [...new Set([...p.roles, ...duties().filter((d) => d.pid === p.id).flatMap((d) => d.row?.roles ?? [])])];
/** Whoever holds all roles of a position may pair a device for it. The organizer may always; info screens and players need music control, as today. */
const lacks = (p, pos) => { const have = rolesOf(p); return have.includes("orga") ? [] : (["info", "player"].includes(pos) ? ["musik"] : S.plan.strands.find((s) => s.id === pos)?.roles ?? []).filter((r) => !have.includes(r)); };
/** What is wrong with the staffing of the shown day, worst first: [{level, id, text, fix?}]. */
const staffing = () => {
  const out = [], p = S.plan, starts = p.entries.flatMap((e) => e.slots.filter((s) => s.people && S.T[s.id].status === "planned").map((s) => [e, s]));
  for (const e of p.entries.filter((x) => x.who && S.T[x.id].status !== "done").sort((a, b) => S.T[a.id].start - S.T[b.id].start)) {
    const t = S.T[e.id], row = rowOf(e.strand), when = `${row.name} ab ${clock(t.start)}`;
    if (missing(e)) out.push({ level: t.start - S.now < 60 ? "bad" : "warn", id: e.id, text: `${when}: ${missing(e)} von ${e.need} offen` });
    for (const id of e.who) {
      const w = personOf(id);
      // shortcut: riders are matched by name, the real app would link the helper to the rider.
      for (const [b, s] of starts) if (s.people.some((q) => q.n === w.name) && S.T[s.id].start < t.end && S.T[s.id].actEnd > t.start) out.push({ level: "warn", id: e.id, text: `${w.name} fährt um ${clock(S.T[s.id].start)} selbst (${catOf(b, s).short}), Schicht ${row.name}` });
      if (row.roles?.length && !w.user && !p.devices.some((d) => d.pos === row.id)) out.push({ level: "warn", id: e.id, device: row.id, text: `${w.name} hat kein Konto, und ${row.name} hat kein Gerät` });
    }
  }
  return [...out, ...S.conflicts.filter((c) => p.entries.find((e) => e.id === c.id)?.who)].sort((a, b) => (b.level === "bad") - (a.level === "bad"));
};
/** Turns typed names into helpers; unknown ones join the list as names without an account. */
const idsOf = (p, text) => text.split(/[,\n]/).map((n) => n.trim()).filter(Boolean).map((name) => {
  let w = p.people.find((x) => x.name.toLowerCase() === name.toLowerCase());
  if (!w) p.people.push((w = { id: `n${++newId}`, name, user: false, roles: [] }));
  return w.id;
});

/** The levers that win time back, each previewable: [{id,label,note,apply}]. */
const leversOf = (plan, T) => {
  const out = [], main = strandOf(plan, "main").filter((e) => T[e.id].status === "planned" && !isEmpty(e));
  const set = (id, patch) => (p) => Object.assign(p.entries.find((e) => e.id === id), patch);
  for (const e of main) {
    if (e.type === "break" && e.dur > e.min) out.push({ id: `d-${e.id}`, label: `${e.title} auf ${e.min} min kürzen`, note: `statt ${e.dur} min`, apply: set(e.id, { dur: e.min }) });
    if (e.type === "buffer" && e.dur > 0) out.push({ id: `b-${e.id}`, label: `Puffer vor ${main[main.indexOf(e) + 1]?.short ?? "Ende"} streichen`, note: `${e.dur} min geplant, federt sonst selbst ab`, apply: set(e.id, { dur: 0, min: 0 }) });
    if (e.kind === "block" && !e.members && e.warm && !e.final && e.slots.length < 5) {
      const before = plan.entries.filter((x) => x.strand === "main")[plan.entries.filter((x) => x.strand === "main").indexOf(e) - 1];
      if (before?.kind === "block" && before.disc === e.disc) out.push({ id: `w-${e.id}`, label: `${e.short} fährt mit ${before.short} ein`, note: "gemeinsame Einfahrzeit, 10 min weniger", apply: set(e.id, { warm: 0 }) });
    }
    if (e.final && e.judge > 4) out.push({ id: `j-${e.id}`, label: `Wertungszeit im ${e.short} auf ${e.judge - 1} min`, note: "braucht das Okay der Juryleitung", apply: set(e.id, { judge: e.judge - 1 }) });
  }
  return out;
};

/** What runs next when someone presses "Weiter": {do, entry, slot, due, label}. */
const nextStep = (plan, prog, T) => {
  for (const e of strandOf(plan, "main")) {
    const p = prog[e.id] ?? {};
    if (p.e != null) continue;
    if (e.kind === "custom") {
      return p.s == null
        ? { do: "startEntry", entry: e, due: T[e.id].start, label: `${e.title} starten` }
        : { do: "endEntry", entry: e, due: Math.max(T[e.id].end, p.s), label: `${e.title} beenden` };
    }
    if (isEmpty(e)) return { do: "skip", entry: e, due: T[e.id].start, label: `${e.short} überspringen` };
    if (p.s == null && T[e.id].warm) return { do: "startEntry", entry: e, due: T[e.id].start, label: `Einfahren ${e.short} starten` };
    for (const s of e.slots) {
      const q = prog[s.id] ?? {};
      if (q.e != null) continue;
      return q.s != null
        ? { do: "endSlot", entry: e, slot: s, due: q.s + (s.kind === "break" ? s.dur : catOf(e, s).act) + jitter(s.id), label: s.kind === "break" ? "Pause beenden" : "Kür beendet" }
        : { do: "startSlot", entry: e, slot: s, due: T[s.id].start + (s === e.slots[0] ? 0 : (jitter(`j${s.id}`) + 0.1) * 0.7), label: `${s.title} starten` };
    }
  }
  return null;
};
/** Acts overrun a little, deterministic; one had trouble with its music. */
const jitter = (id) => {
  if (id === "a12") return 3;
  const n = [...id].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 97, 7);
  return (n / 97) * 1.1 - 0.2;
};
const doStep = (plan, prog, step, t) => {
  const { entry: e, slot: s } = step, P = (id, v) => (prog[id] = { ...prog[id], ...v });
  if (step.do === "skip") P(e.id, { s: t, e: t });
  if (step.do === "startEntry") P(e.id, { s: t });
  if (step.do === "endEntry") P(e.id, { e: t });
  if (step.do === "startSlot") { if (prog[e.id]?.s == null) P(e.id, { s: t }); P(s.id, { s: t }); }
  if (step.do === "endSlot") {
    P(s.id, { e: t });
    if (s === e.slots.at(-1)) P(e.id, { e: Math.max(...e.slots.map((x) => prog[x.id].e + (x.kind === "break" ? 0 : catOf(e, x).judge))) });
  }
};

/** Copy of the plan as one audience may see it. A projection, not CSS: hidden data never reaches the view. */
const project = (plan, role) => {
  const inside = ["orga", "medien", "jury", "moderation", "musik"].includes(role);
  const p = structuredClone(plan);
  if (inside) {
    if (!["orga", "medien"].includes(role)) p.markers = [];
    return p;
  }
  p.markers = []; p.people = []; p.tasks = []; p.devices = []; p.pool = []; p.out = []; p.loose = [];
  p.strands = p.strands.filter((s) => !s.internal);
  p.entries = p.entries.filter((e) => p.strands.some((s) => s.id === e.strand) && !(e.strand !== "main" && e.internal)).map(({ say, jury, links, awards, fixedWhy, members, extraWarm, who, need, ...e }) =>
    e.internal || e.type === "buffer" ? { ...e, title: "Pause", short: "Pause", type: "break", internal: false } : e);
  return p;
};

// ------------------------------------------------------------------ helpers
const clock = (t) => { const m = Math.round(t); return `${String(Math.floor(m / 60) % 24).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`; };
const mins = (m) => { const r = Math.round(m); return r >= 60 ? `${Math.floor(r / 60)}:${String(r % 60).padStart(2, "0")} h` : `${r} min`; };
const mmss = (m) => { const s = Math.max(0, Math.round(m * 60)); return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`; };
const signed = (m) => { const r = Math.round(m); return r > 0 ? `+${r}` : r < 0 ? `−${-r}` : "±0"; };

// -------------------------------------------------------------------- state
// Every day has its own plan. The clock runs on LIVE; the others are looked at before or after.
const LIVE = 1;
const nowOf = (day) => (day === LIVE ? S.live : day < LIVE ? DAY1 : DAY0 - 1);
const S = {
  shift: 0, days: [], day: LIVE, live: DAY0, T: {}, history: [], offset: 0,
  get plan() { return this.days[this.day].plan; }, set plan(p) { this.days[this.day].plan = p; },
  get prog() { return this.days[this.day].prog; }, set prog(p) { this.days[this.day].prog = p; },
  get base() { return this.days[this.day].base; }, set base(b) { this.days[this.day].base = b; },
  get now() { return nowOf(this.day); }, set now(t) { this.live = t; },
};
const dateOf = (day) => new Date(2027, 1, 12 + day);
const dayName = (day) => dateOf(day).toLocaleDateString("de-DE", { weekday: "long" });
const dayLong = (day) => dateOf(day).toLocaleDateString("de-DE", { weekday: "long", day: "numeric", month: "long", year: "numeric" });
const dayOf = (id) => S.days.findIndex((d) => d.plan.entries.some((e) => e.id === id || e.members?.some((m) => m.id === id) || e.slots.some((s) => s.id === id)));
const timesOf = (day) => { const d = S.days[day]; return compute(d.plan, d.prog, nowOf(day), d.base); };
const rowOf = (id) => S.plan.strands.find((s) => s.id === id);
/** "Haupthalle: Parallel dazu", or just the hall when it has one row. */
const rowName = (s) => { const h = S.plan.halls.find((x) => x.id === s.hall); return S.plan.strands.filter((x) => x.hall === s.hall).length > 1 ? `${h.name}: ${s.name}` : h.name; };
const showDay = (day) => { S.day = day; recompute(); };
const recompute = () => {
  // Side halls start and end by the clock; only the main hall waits for "Weiter".
  const T = compute(S.plan, S.prog, S.now, S.base);
  for (const e of S.plan.entries) if (e.strand !== "main") {
    const p = S.prog[e.id];
    if (!p && T[e.id].start <= S.now) S.prog[e.id] = { s: T[e.id].start };
    if (S.prog[e.id] && S.prog[e.id].e == null && S.prog[e.id].s + e.dur <= S.now) S.prog[e.id].e = S.prog[e.id].s + e.dur;
  }
  S.T = compute(S.plan, S.prog, S.now, S.base);
  S.slack = slackOf(S.plan, S.T);
  S.conflicts = conflictsOf(S.plan, S.T);
  S.step = nextStep(S.plan, S.prog, S.T);
  const ref = S.step?.slot ?? S.step?.entry;
  // Against the plan as it is now, like the app: reordering future starts is no delay.
  if (S.day === LIVE) S.offset = ref ? S.T[ref.id].start - compute(S.plan)[ref.id].start - S.shift : 0;
};
/** Moves the clock; with the autopilot everything due on the way happens. */
const advance = (to, auto = true) => {
  const shown = S.day;
  S.day = LIVE;
  while (auto) {
    const step = nextStep(S.plan, S.prog, compute(S.plan, S.prog, S.now, S.base));
    if (!step || step.due > to) break;
    S.now = Math.max(S.now, step.due);
    doStep(S.plan, S.prog, step, S.now);
  }
  S.now = Math.max(S.now, to);
  recompute();
  if (shown !== LIVE) showDay(shown);
};
const reset = () => {
  S.days = eventPlans().map((plan) => ({ plan, prog: {}, base: compute(plan) }));
  S.pub = true; S.day = LIVE; S.history = []; S.now = DAY0; S.shift = 0;
  // Earlier days ran exactly as planned.
  for (const d of S.days.slice(0, LIVE)) for (const e of d.plan.entries) {
    d.prog[e.id] = { s: d.base[e.id].start, e: d.base[e.id].end };
    for (const s of e.slots) d.prog[s.id] = { s: d.base[s.id].start, e: d.base[s.id].actEnd };
  }
  if (typeof resetPeople !== "undefined") { resetPeople(); resetMusic(); Desk.clear(); }
  recompute();
  // Walk the side halls along with the clock up to mid-morning.
  for (let t = DAY0; t <= 707; t += 5) advance(t);
  advance(708.6);
  if (typeof resetPhotos !== "undefined") resetPhotos(); // looks at which acts already ran
};
const entry = (id) => S.plan.entries.find((e) => e.id === id || e.members?.some((m) => m.id === id));
/** An entry, or one category of a double jury. */
const partOf = (id) => { const e = entry(id); return e?.members?.find((m) => m.id === id) ?? e; };
const slotOf = (id) => { for (const e of S.plan.entries) { const s = e.slots.find((x) => x.id === id); if (s) return [e, s]; } return []; };
const locked = (id) => S.prog[id]?.s != null;

/** Markers sit at a clock time or move with an entry. */
const markT = (m) => (m.to && S.T[m.to] ? S.T[m.to].start + m.off : m.t);

/** One undoable change of the plan. */
const edit = (label, fn) => {
  // Cloned in one go, so the days keep sharing their halls and rows.
  const before = structuredClone(S.days.map((d) => d.plan));
  if (fn(S.plan) === false) return false;
  S.history.push({ label, plans: before, started: new Set(Object.keys(S.days[LIVE].prog)) });
  recompute();
  return true;
};
const undo = () => {
  const h = S.history.pop();
  if (h?.plans) {
    S.days = h.plans.map((plan, i) => ({ ...S.days[i], plan }));
    if (S.day >= S.days.length) S.day = LIVE;
    // Other rows start by the clock: forget starts the undone edit caused.
    for (const e of S.days[LIVE].plan.entries) if (e.strand !== "main" && !h.started.has(e.id)) delete S.days[LIVE].prog[e.id];
  }
  if (h) recompute();
  return h?.label;
};
let newId = 0;
const notPast = (t) => Math.max(t, Math.ceil(S.now / 5) * 5);
const Edit = {
  set: (id, patch, label = "Änderung") => edit(label, () => { Object.assign(entry(id), patch); }),
  add: (id, key, d, min = 0) => edit("Dauer", () => { const e = partOf(id); e[key] = Math.max(min, Math.round(e[key]) + d); }),
  /** Neighbour swap among entries of one hall; started entries stay put. */
  move: (id, dir) => edit("Verschoben", (p) => {
    const list = strandOf(p, entry(id).strand).filter((e) => !locked(e.id)), i = list.findIndex((e) => e.id === id), o = list[i + dir];
    if (i < 0 || !o) return false;
    const a = p.entries.findIndex((e) => e.id === id), b = p.entries.findIndex((e) => e.id === o.id);
    [p.entries[a], p.entries[b]] = [p.entries[b], p.entries[a]];
  }),
  /** Puts an entry at a time in a hall. In the main hall the order follows the time; `free` keeps a gap in front. */
  placeAt: (id, strand, at, free) => edit("Verschoben", (p) => {
    const before = Edit.beforeAt(id, strand, at), e = detach(p, id), i = p.entries.indexOf(e);
    p.entries.splice(i, 1);
    at = notPast(at);
    delete e.anchor;
    e.strand = strand;
    if (strand !== "main") { e.fixed = null; e.earliest = at; p.entries.splice(i, 0, e); return; }
    if (e.fixed != null) e.fixed = at; else e.earliest = free ? at : null;
    p.entries.splice(before ? p.entries.findIndex((x) => x.id === before) : p.entries.findLastIndex((x) => x.strand === "main") + 1, 0, e);
  }),
  /** The main entry a drop at this time goes in front of. */
  beforeAt: (id, strand, at) => {
    const mid = at + (S.T[id].end - S.T[id].start) / 2;
    return strand === "main" ? strandOf(S.plan, "main").find((o) => o.id !== id && !locked(o.id) && !isEmpty(o) && (S.T[o.id].start + S.T[o.id].end) / 2 > mid)?.id : undefined;
  },
  insertAfter: (id, e) => edit(`${e.title} eingefügt`, (p) => { p.entries.splice(p.entries.findIndex((x) => x.id === id) + 1, 0, { id: `n${++newId}`, short: e.title, kind: "custom", slots: [], strand: entry(id).strand, ...e }); }),
  addTo: (strand, e) => edit(`${e.title} eingefügt`, (p) => { p.entries.push({ id: `n${++newId}`, short: e.title, kind: "custom", slots: [], strand, ...e }); }),
  /** Takes an entry out. Categories and finals keep their acts and wait in the pool; guests go home, breaks go. */
  remove: (id) => edit("Gelöscht", (p) => {
    if (locked(entry(id).id)) return false;
    const e = detach(p, id);
    if (e.kind === "block") {
      if (goHome(p, e.slots.filter((s) => s.own)) === false) return false;
      loosen(p, [...(e.members ?? []).map((m) => m.id), ...e.slots.map((s) => s.id)]);
      e.slots = e.slots.filter((s) => isStart(s) && !s.own);
      if (!e.open) p.pool.push(e);
    } else for (const x of p.entries) x.links = x.links?.filter((l) => l.from !== id);
    loosen(p, [id]);
    p.entries = p.entries.filter((x) => x !== e);
  }),
  /** Gives a category or final from the pool a place, in front of `before` (null: last). */
  plan: (id, day, before) => edit("Eingeplant", (p) => {
    const i = p.pool.findIndex((e) => e.id === id), { entries } = S.days[day].plan;
    if (i < 0 || day < LIVE || S.days[day].prog[before]?.s != null) return false;
    const [e] = p.pool.splice(i, 1);
    Object.assign(e, { fixed: null, earliest: null });
    if (e.skip) for (const b of S.days.slice(LIVE).flatMap((d) => d.plan.entries)) if (b.kind === "block" && b.heat === e.skip && !S.days.some((d) => d.prog[b.id]?.s != null)) { e.slots.push(...b.slots.filter(isStart).map((s) => ({ ...s, own: s.own ?? ownOf(b) }))); b.slots = []; }
    entries.splice(before ? entries.findIndex((x) => x.id === before) : entries.findLastIndex((x) => x.strand === "main") + 1, 0, e);
  }),
  /** Withdraws an act, or deletes a break inside a block. */
  slotOut: (id) => edit("Abgemeldet", (p) => {
    const [e, s] = slotOf(id);
    if (locked(id)) return false;
    loosen(p, [id]);
    e.slots.splice(e.slots.indexOf(s), 1);
    if (s.kind === "break") return;
    if (e.members) e.slots = interleave(e.members, e.slots);
    for (const d of S.days) for (const x of d.plan.entries) for (const a of x.awards ?? []) for (const q of a.places) if (q.act === id) q.act = null;
    p.out.push({ ...bare(s), own: ownOf(catOf(e, s)) });
  }),
  slotBack: (id) => edit("Abmeldung zurückgenommen", (p) => { const i = p.out.findIndex((s) => s.id === id); if (goHome(p, [p.out[i]]) === false) return false; p.out.splice(i, 1); }),
  moveSlot: (id, dir) => edit("Startfolge", () => {
    const [e] = slotOf(id), i = e.slots.findIndex((s) => s.id === id), j = i + dir;
    if (locked(id) || !e.slots[j] || locked(e.slots[j].id)) return false;
    [e.slots[i], e.slots[j]] = [e.slots[j], e.slots[i]];
  }),
  breakBefore: (id, dur, title = "Pause") => edit("Pause eingefügt", () => { const [e] = slotOf(id); e.slots.splice(e.slots.findIndex((s) => s.id === id), 0, { id: `n${++newId}`, kind: "break", title, dur, club: "", riders: "" }); }),
  /** Puts an act in front of another one (null: last), also into another category's block as a guest. */
  placeSlot: (id, into, beforeId) => edit("Startfolge", () => {
    const [e, s] = slotOf(id), to = entry(into);
    if (locked(id) || beforeId === id || (to !== e && (to.members || e.members || to.final || e.final || to.kind !== "block"))) return false;
    if (to !== e && s.kind !== "break") { const own = ownOf(s.own ?? e); if (own.id === to.id) delete s.own; else s.own = own; }
    e.slots.splice(e.slots.indexOf(s), 1);
    to.slots.splice(beforeId ? to.slots.findIndex((x) => x.id === beforeId) : to.slots.length, 0, s);
  }),
  join: (ids) => edit("Doppeljury gebildet", (p) => {
    const list = p.entries.filter((e) => ids.includes(e.id));
    if (list.length < 2 || list.some((e) => e.kind !== "block" || locked(e.id) || isEmpty(e))) return false;
    const was = S.base[list[0].id], gid = joinBlocks(p, ids);
    if (was) S.base[gid] ??= was;
  }),
  /** Puts a category right before or behind the double jury it leaves. */
  takeOut: (id, front) => edit("Herausgenommen", (p) => {
    const g = entry(id);
    if (locked(g.id)) return false;
    const i = p.entries.indexOf(g), e = detach(p, id);
    if (front) { p.entries.splice(p.entries.indexOf(e), 1); p.entries.splice(i, 0, e); }
  }),
  split: (id) => edit("Doppeljury aufgelöst", (p) => {
    const e = entry(id);
    if (locked(e.id)) return false;
    let cat = e.members[0].id;
    for (const s of e.slots) s.kind === "break" ? (s.cat = cat) : (cat = s.cat);
    p.entries.splice(p.entries.indexOf(e), 1, ...e.members.map((m) => ({ ...m, slots: e.slots.filter((s) => s.cat === m.id).map(bare) })));
    repoint(p, e.id, e.members[0].id);
  }),
  /** Who a category of a double jury warms up with: "start", "own" or another later category. */
  warmWith: (id, cat, how) => edit("Einfahren", () => {
    const e = entry(id);
    if (locked(e.id) || (how !== "start" && e.slots.find(isStart).cat === cat)) return false;
    e.extraWarm = (e.extraWarm ?? []).map((g) => ({ ...g, cats: g.cats.filter((c) => c !== cat) })).filter((g) => g.cats.length);
    if (how === "own" || how === "first") e.extraWarm.push({ cats: [cat], min: 5, first: how === "first" });
    else if (how !== "start") e.extraWarm.find((g) => g.cats.includes(how)).cats.push(cat);
  }),
  /** Every category warms up alone, one after another at the start. */
  warmRow: (id) => edit("Einfahren", () => { const e = entry(id), first = e.slots.find(isStart).cat; if (locked(id)) return false; e.extraWarm = e.members.filter((m) => m.id !== first).map((m) => ({ cats: [m.id], min: e.extraWarm?.find((g) => g.cats.includes(m.id))?.min ?? 5, first: true })); }),
  warmMin: (id, i, d) => edit("Einfahrzeit", () => { const g = entry(id).extraWarm[i]; g.min = Math.max(1, g.min + d); }),
  /** Moves an entry to a day, in front of `before` (null: last). Slots tied to it come along. */
  toDay: (id, day, before, at) => edit("Verschoben", (p) => {
    if (locked(entry(id).id) || day < LIVE || before === id || before === entry(id).id || (before && S.days[day].prog[before]?.s != null)) return false;
    const e = detach(p, id), to = S.days[day].plan, ids = [e.id, ...e.slots.map((s) => s.id), ...(e.members ?? []).map((m) => m.id)];
    const along = to === p ? [] : p.entries.filter((x) => ids.includes(x.anchor?.to) && !locked(x.id));
    p.entries = p.entries.filter((x) => x !== e && !along.includes(x));
    if (to !== p) { to.markers.push(...p.markers.filter((m) => ids.includes(m.to))); p.markers = p.markers.filter((m) => !ids.includes(m.to)); }
    if (e.strand === "main") e.earliest = null;
    else if (to !== p) { e.earliest = at ?? Math.round(S.T[id].start); delete e.anchor; }
    to.entries.splice(before ? to.entries.findIndex((x) => x.id === before) : e.strand === "main" ? to.entries.findLastIndex((x) => x.strand === "main") + 1 : to.entries.length, 0, e, ...along);
  }),
  addDay: () => edit("Tag angelegt", (p) => { S.days.push({ plan: { ...shared(p), tasks: [], markers: [], entries: [] }, prog: {}, base: {} }); }),
  /** Adds or changes a row; `hallName` opens a new area for it. */
  row: ({ id, name, kind, hall, hallName, roles = [] }) => edit("Zeile", (p) => {
    if (hallName) p.halls.push({ id: (hall = `h${++newId}x`), name: hallName });
    if (id) return void Object.assign(p.strands.find((s) => s.id === id), { name, ...(kind === "shift" ? { roles } : {}) });
    const at = p.strands.findLastIndex((s) => s.hall === hall) + 1;
    p.strands.splice(at || p.strands.length, 0, { id: `r${++newId}`, hall, kind, name, internal: kind === "shift", ...(kind === "shift" ? { roles } : {}) });
  }),
  dropRow: (id) => edit("Zeile gelöscht", (p) => {
    if (id === "main") return false;
    const { hall } = rowOf(id);
    p.strands.splice(p.strands.findIndex((s) => s.id === id), 1);
    if (!p.strands.some((s) => s.hall === hall)) p.halls.splice(p.halls.findIndex((h) => h.id === hall), 1);
    for (const d of S.days) { d.plan.entries = d.plan.entries.filter((e) => e.strand !== id); d.plan.tasks.forEach((k) => { if (k.pos === id) k.pos = null; }); }
    p.devices.forEach((d) => { if (d.pos === id) d.pos = null; });
  }),
  assign: (id, pid) => edit("Eingeteilt", (p) => { const x = p.entries.find((e) => e.id === id) ?? p.tasks.find((k) => k.id === id); if (x.who.includes(pid)) return false; x.who.push(pid); }),
  unassign: (id, pid) => edit("Ausgetragen", (p) => { const x = p.entries.find((e) => e.id === id) ?? p.tasks.find((k) => k.id === id); x.who = x.who.filter((w) => w !== pid); }),
  /** Adds to or changes one of the lists people, tasks or devices. */
  put: (list, x, label) => edit(label, (p) => { const old = p[list].find((o) => o.id === x.id); old ? Object.assign(old, x) : p[list].push({ ...x, id: `n${++newId}` }); }),
  drop: (list, id, label) => edit(label, (p) => {
    p[list].splice(p[list].findIndex((o) => o.id === id), 1);
    if (list === "people") { for (const d of S.days) for (const x of [...d.plan.entries, ...d.plan.tasks]) if (x.who) x.who = x.who.filter((w) => w !== id); p.devices.forEach((d) => { if (d.by === id) d.by = null; }); }
  }),
  repattern: (id) => edit("Muster neu gesetzt", () => { const e = entry(id); e.slots = interleave(e.members, e.slots); }),
  mark: (m) => edit("Marker", (p) => { const old = p.markers.find((x) => x.id === m.id); if (old) p.markers[p.markers.indexOf(old)] = m; else p.markers.push({ ...m, id: `m${++newId}x` }); }),
  unmark: (id) => edit("Marker gelöscht", (p) => { p.markers = p.markers.filter((m) => m.id !== id); }),
  link: (from, to, lag = 0) => edit("Verknüpft", () => { const e = entry(to); if (from === to || (e.links ?? []).some((l) => l.from === from)) return false; e.links = [...(e.links ?? []), { from, lag, why: "neu" }]; }),
};
