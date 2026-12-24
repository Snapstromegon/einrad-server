# A rerun is a second timeplan slot

A start that has to run again (Wiederholung), usually later, e.g. at the end of its group, is a second slot: a `timeplan_slots` row with `rerun`, naming the original start (the act, or the finalist slot by heat and number), with its own `started_at`, `ended_at` and `music_started_at`. The first run stays as it is, done and with its times. Whoever plans the competition schedules it into any start block that hasn't ended, for a start that has begun (also the running one), moves it like any start and removes it while it hasn't started. A start waits for at most one rerun.

A rerun has its start's start number and takes none from the count (ADR 0040), and its start's durations and jury. It goes to the end of the block: reruns stored last stay behind the starts that aren't stored, so scheduling one doesn't fix the block's order.

We rejected resetting the first run (undoing its progress and blocking until it ran again): it moves the replay to the present, rewrites what happened and needs special cases for ended blocks. A rerun has no home block, so nothing drops it silently: deleting its block is refused, and resetting the order keeps it.
