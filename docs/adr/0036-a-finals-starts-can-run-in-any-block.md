# A final's starts can run in any block

Interleaving two start blocks (ADR 0027) was only possible between Vorlauf blocks: a final's block took only the final's own starts, and those went nowhere else (ADR 0014). That ruled out finals and nearly all groups, as groups start in their finals (ADR 0015).

**A block has a home, a category or a final, and holds any starts.** A final's starts are its finalist slots and its direct acts. Like acts, they run in their home block unless they are placed in another one, and return there when they are taken out. So two finals, two groups, or a final and a Vorlauf can alternate in one block, by hand or with `combine_blocks`. A final keeps exactly one block of its own; without it the final isn't planned and none of its starts run. An own block left empty is skipped like any other.

**Combined blocks show as one.** An emptied home block whose starts all run in one other block no longer shows; the other carries both names ("EWU13 + EMU13"), in the order of their first starts. This is read from where the starts run, not stored, so separating them brings both blocks back. A block with an own earliest start keeps showing, as that still shifts what follows; `combine_blocks` hands it on to the next entry.

**A stored place says which start it is for.** An act has a place either for its Vorlauf or, when that is skipped, for its start in the final. The block used to tell them apart. Now `timeplan_slots.in_final` does, and a place counts only for the start it was made for. So skipping a Vorlauf doesn't pull a hand-placed Vorlauf act into the final's order, and running it again puts it back.

**The jury follows the starts.** A final's jury judges its finalist slots and its direct acts, wherever they run. Its day and its block are those of its first start, not those of its own block.

**Alternatives.** A separate table for places in a final would keep an act's places in both rounds, but spread one block's order over two tables. Deleting a heat's places whenever its skip changes needs no column, but loses the manual order each time.
