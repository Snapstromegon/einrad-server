# Start numbers belong to starts and are stored only once sealed

The organizers want numbers that count up through the whole event and can still move while they plan, but never change once announced (#470). The livestream and the video archive use them.

**A number belongs to a start, not to an act:** an act in its own run (its Vorlauf, or the final it starts in directly), or a finalist slot. So an act has one number in the Vorlauf and another in the final, and finalist slots have theirs before anyone is placed. Breaks have none.

**Until sealed, numbers are derived on read:** 1..n over the starts in the planned order of `timeplan::load`. Nothing is stored, so every change to the plan renumbers without gaps. Unplanned starts have none.

**Sealing stores them** in `start_numbers`: the planned starts in order, then every other one (withdrawn or incomplete acts, unplanned finalist slots). No number changes afterwards; a withdrawn or deleted start leaves a gap. Database triggers give each act and finalist slot inserted later the next number, however it is created. Taking the seal back deletes the rows. Publishing the start list has nothing to do with numbers.

**A finalist slot is named by heat and number**, not by its `final_slots` row, which every edit of a final replaces. Slots therefore count per heat through a final, and the pair is unique. A place removed from a sealed final and added again gets its old number.

**A row outlives its act or heat** (`ON DELETE SET NULL`). Rows are only deleted all at once, so "highest plus one" never reuses a number. Replacing the competition recreates heats and finals: acts keep their numbers, finalist slots get new ones.

One competition per database (ADR 0001), so there is nothing to scope the numbers by.
