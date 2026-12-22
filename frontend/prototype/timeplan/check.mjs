// Self-check of the prototype's engine: node check.mjs
import assert from "node:assert";
import { readFileSync } from "node:fs";
import vm from "node:vm";
const run = (s) => vm.runInThisContext(s);
run(readFileSync(new URL("engine.js", import.meta.url), "utf8"));
const { S, reset, Edit, undo, advance, project, clock, strandOf, compute, leversOf, entry, showDay, timesOf, conflictsOf, warmKey } = run("({S,reset,Edit,undo,advance,project,clock,strandOf,compute,leversOf,entry,showDay,timesOf,conflictsOf,warmKey})");
reset();
if (process.argv[2]) for (const e of S.plan.entries) console.log(e.strand.padEnd(5), e.id.padEnd(7), clock(S.base[e.id].start), clock(S.base[e.id].end), "|", clock(S.T[e.id].start), clock(S.T[e.id].end), S.T[e.id].status, S.slack[e.id] ?? "", e.title), 0;
console.log("now", clock(S.now), "offset", S.offset.toFixed(1), "step", S.step.label, "\n", S.conflicts.map((c) => c.text).join("\n "));
assert.equal(S.base["E EM"].start, 940, "fixed point holds in the plan");
assert(S.offset > 2 && S.offset < 25, "opens mid-event with a delay");
assert.equal(S.T.EMU21.start, S.T.EMU21.end, "empty block takes no time");
assert.equal(S.T.w5.end, S.T["E EM"].start - 10, "anchored slot follows its target");
// A delay in the main hall moves the anchored slots of the other hall.
const w4 = S.T.w4.start;
Edit.add("EWU15", "warm", 10);
assert(S.T.w4.start > w4 + 5, "delay reaches the warm-up hall");
undo();
assert(Math.abs(S.T.w4.start - w4) < 1e-6, "undo restores");
// Buffers absorb: the delay after the buffer is smaller than before it.
const d = (id) => S.T[id].start - S.base[id].start;
assert(d("E EM") < d("PU11"), "buffer and gap absorb delay");
assert(leversOf(S.plan, S.T).length > 2);
const pub = JSON.stringify(project(S.plan, "public"));
assert(!/Jurywechsel|Lehrerzimmer|Reinigung|Bauchbinde/.test(pub), "public projection hides internals");

{ const id = "PU13", at = entry(id).slots[3].id, before = entry(id).slots[2].id, count = () => S.plan.entries.flatMap((e) => e.slots).filter((s) => s.kind === "break").length, had = count();
  Edit.breakBefore(at, 5, "Wischen"); assert.equal(count(), had + 1);
  Edit.repattern(id); assert.equal(count(), had + 1, "a break survives a new pattern"); assert.equal(entry(id).slots[3].kind, "break"); assert.equal(entry(id).slots[2].id, before);
  Edit.split(id); assert.equal(count(), had + 1, "a break survives the split"); undo(); undo(); undo(); }
advance(1230);
assert.equal(S.T.award.status, "done", "the day runs to its end");
// Double juries.
reset();
const pat = (id) => { const e = entry(id); return e.slots.map((s) => "ABC"[e.members.findIndex((m) => m.id === s.cat)] ?? "").join(""); };
assert.equal(pat("PU13"), "ABABCBC", "three categories chain over two tables");
const end = () => S.T[entry("PU13").id].end, slow = end();
Edit.set("PU13", { overlap: true });
assert(end() < slow - 5, "overlapping judging wins time");
{ const e = entry("PU13"), byTable = [[], []]; e.slots.forEach((s) => byTable[s.table].push(S.T[s.id]));
  for (const t of byTable) t.forEach((q, i) => assert(!i || q.start >= t[i - 1].end - 1e-6, "a table never judges two acts at once"));
  const all = e.slots.map((s) => S.T[s.id]); all.forEach((q, i) => assert(!i || q.start >= all[i - 1].actEnd, "one act on the floor")); }
undo();
const n = S.plan.entries.length, off = S.offset;
assert(Edit.join(["EWU15", "EWU17"]));
assert.equal(pat("EWU15"), "ABABABA"); assert.equal(S.plan.entries.length, n - 1);
assert(Math.abs(S.offset - off) < 0.01, "re-planning is no delay"); assert(S.T["JE EW"].start >= S.T["EWU15"].start, "links to members hold");
Edit.split("EWU15"); assert.equal(entry("EWU17").slots.length, 3); assert.equal(entry("EWU15").slots.length, 4);
undo(); undo();
const guest = entry("EWU17").slots[0].id;
assert(Edit.placeSlot(guest, "EWU15", null)); assert.equal(entry("EWU15").slots.at(-1).own.short, "EWU17"); undo();
{ const id = "PU13", at = entry(id).slots[3].id, before = entry(id).slots[2].id, count = () => S.plan.entries.flatMap((e) => e.slots).filter((s) => s.kind === "break").length, had = count();
  Edit.breakBefore(at, 5, "Wischen"); assert.equal(count(), had + 1);
  Edit.repattern(id); assert.equal(count(), had + 1, "a break survives a new pattern"); assert.equal(entry(id).slots[3].kind, "break"); assert.equal(entry(id).slots[2].id, before);
  Edit.split(id); assert.equal(count(), had + 1, "a break survives the split"); undo(); undo(); undo(); }
advance(1230); assert.equal(S.T.award.status, "done", "a day with a double jury runs through");
// Warm-ups shared by some categories of a double jury.
reset();
{ const e = entry("PU13"), w = S.T[warmKey(e, e.extraWarm[0])], first = e.slots.find((s) => s.cat === "P15+");
  assert(Math.abs(w.end - S.T[first.id].start) < 1e-6 && w.end - w.start > 3.9, "the late category warms up right before its first act");
  const was = S.T[entry("PU13").id].end; assert(Edit.warmWith("PU13", "P15+", "start")); assert(Math.abs(was - 4 - S.T[entry("PU13").id].end) < 1e-6, "sharing the first warm-up saves it"); undo();
  assert.equal(Edit.warmWith("PU13", "PU13", "own"), false, "the first category always warms up at the start"); }
// Days: independent clocks, moves between them, shared rows.
showDay(0); assert(S.plan.entries.every((e) => S.T[e.id].status === "done"), "yesterday is over");
showDay(2); assert(S.plan.entries.every((e) => S.T[e.id].status === "planned"), "tomorrow is ahead");
{ const live = S.offset; advance(S.live + 5); assert.equal(S.day, 2); assert(Math.abs(S.offset - live) < 5, "the live day keeps running"); }
showDay(1);
assert(Edit.toDay("PU11", 2, "u2")); assert(!entry("PU11") && !entry("w4"), "its warm-up slot comes along"); showDay(2);
assert(S.T.w4.end <= S.T.PU11.start - 10 + 1e-6); assert(S.T.PU11.start < S.T.u2.start); showDay(1);
assert(Edit.toDay("PU13", 2, null)); showDay(2); assert(S.conflicts.every((c) => !/Abhängigkeit/.test(c.text))); showDay(1); undo(); undo(); assert(entry("w4"));
assert(Edit.toDay("EWU17", 2, null)); showDay(2); Edit.toDay("E EW", 1, null); showDay(1); assert(S.conflicts.some((c) => /erst am Sonntag/.test(c.text)), "a final before its heat is flagged"); undo(); undo();
Edit.row({ name: "Kuchen", kind: "shift", hallName: "Foyer" }); const r = S.plan.strands.at(-1); assert.equal(S.days[2].plan.strands.at(-1), r, "rows exist on every day");
Edit.addTo(r.id, { type: "shift", title: "S", dur: 60, earliest: 900, who: ["p6"] }); assert(S.conflicts.some((c) => /Paul Klein ist doppelt/.test(c.text)));
assert(!JSON.stringify(project(S.plan, "public")).includes("Spätschicht"), "shifts stay internal");
Edit.dropRow(r.id); assert.equal(S.plan.halls.length, 4); undo(); undo(); undo(); assert.equal(S.plan.strands.length, 11);
Edit.addDay(); assert.equal(S.days.length, 4); showDay(3); assert.deepEqual(S.conflicts, []); undo(); assert.equal(S.day, 1);
// A category leaves its double jury.
reset();
{ const g = entry("PU13").id, n = S.plan.entries.length; assert.notEqual(g, "PU13");
  assert(Math.abs(S.T.PU15.start - S.T[g].start) < 1e-6 && S.T["P15+"].start > S.T.PU15.start, "every category has its own time");
  Edit.placeAt("PU15", "main", S.T.EWU17.start - 30); assert.equal(S.plan.entries.length, n + 1);
  const o = () => strandOf(S.plan, "main").map((e) => e.id); assert(o().indexOf("PU15") < o().indexOf("EWU17"), "moved to its new place");
  assert.equal(pat("PU13"), "ABAB"); assert.equal(entry("PU15").slots.length, 3); assert(entry("PU15").warm > 0 && entry("PU15").slots.every((s) => !s.cat));
  Edit.takeOut("PU13", true); assert(!entry("P15+").members && o().indexOf("PU13") < o().indexOf("P15+"), "two left: the group is gone"); assert(!entry(g)); assert(S.plan.markers.every((m) => !m.to || entry(m.to) || S.T[m.to]));
  undo(); undo(); assert.equal(pat("PU13"), "ABABCBC");
  Edit.takeOut("PU13", false); assert(!entry("PU15").extraWarm.some((x) => x.cats.includes(entry("PU15").slots[0].cat))); advance(1230); assert.equal(S.T.award.status, "done"); }
reset(); assert(Edit.toDay("PU15", 2, null)); assert.equal(pat("PU13"), "ABAB"); showDay(2); assert(entry("PU15") && S.plan.markers.some((m) => m.to === "PU15"), "its marker comes along"); undo(); showDay(1);
// Shift plan: staffing, roles from work, helpers.
reset(); { const { rolesOf, lacks, staffing, idsOf } = run("({rolesOf,lacks,staffing,idsOf})"), texts = () => staffing().map((x) => x.text).join("\n");
  assert(/Musikregie ab 14:00: 1 von 1 offen/.test(texts()) && /Paul Klein fährt um/.test(texts()), texts()); assert(!/Nele Richter hat kein Konto/.test(texts()), "a device stands in for the account");
  const who = (id) => S.plan.people.find((p) => p.id === id), roles = (id) => rolesOf(who(id)).join();
  assert.equal(roles("p7"), "checkin", "the role holds outside the shift"); assert.equal(roles("p5"), ""); assert.deepEqual(lacks(who("p7"), "checkin"), []); assert.deepEqual(lacks(who("p7"), "info"), ["musik"]); assert.deepEqual(lacks(who("p1"), "musik"), [], "organizer pairs any");
  Edit.assign("k10", "p5"); assert(!/Musikregie/.test(texts())); assert.equal(roles("p5"), "musik"); assert.equal(Edit.assign("k10", "p5"), false); Edit.unassign("k10", "p5"); assert.equal(roles("p5"), ""); undo(); undo(); assert(/Musikregie/.test(texts()));
  Edit.drop("devices", "d1", "x"); Edit.drop("devices", "d4", "x"); assert(/Nele Richter hat kein Konto/.test(texts())); undo(); undo();
  Edit.drop("people", "p5", "x"); assert(S.days.every((d) => d.plan.entries.every((e) => !e.who?.includes("p5")))); undo(); assert.equal(S.days[2].plan.people, S.plan.people, "one helper list for all days");
  edit: { const n = S.plan.people.length; assert.deepEqual(idsOf(S.plan, "max müller, Neu Eins"), ["p1", S.plan.people.at(-1).id]); assert.equal(S.plan.people.length, n + 1); }
  assert(!/Greta Bauer|Notebook|Wechselgeld/.test(JSON.stringify(project(S.plan, "public"))), "helpers stay internal"); }
// A new order takes along what is tied to a start, and nothing else in the other rows.
{ reset(); const at = () => Object.fromEntries(S.plan.entries.filter((e) => e.strand !== "main").map((e) => [e.id, S.T[e.id].start])), before = at();
  Edit.placeAt("KGU15", "main", S.T.PU11.start, false); assert.equal(Math.round(S.T["E EM"].start - S.T.w5.end), 10); assert.notEqual(at().w5, before.w5);
  for (const e of S.plan.entries) if (e.strand !== "main" && !e.anchor) assert.equal(at()[e.id], before[e.id], e.id); reset(); }
console.log("ok");
