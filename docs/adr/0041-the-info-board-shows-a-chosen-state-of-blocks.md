# The info board shows a chosen state of blocks

What the board shows during a custom entry or a break inside a start block is an **info board state** in the database: a unique name, a mode (together, or one block after the other every n seconds) and an ordered, non-empty set of blocks from a closed set. Every custom entry and break refers to one; the foreign key keeps a used state, and checks keep start blocks, acts and finalist slots without one. Running acts, warm-up, judging and the time between entries keep their fixed views. This replaces the `show_photos` switch.

- **A block with nothing to show is skipped**, and if none has anything the clock shows. The ceremony block (`award`) is empty until the music control shows a ceremony step (ADR 0042), except that with the break image also listed the break image stands in for it: "Siegerehrung" looks as award ceremonies did before.
- **"Siegerehrung" and "Countdown" are the defaults** for a new custom entry and a new break (also from a competition file or an API call that names none). So they can't be renamed or deleted; their mode and blocks can change. There is no setting for the default.
- **The prediction carries the state** of each custom entry and break, without its name (an internal entry is a "Pause" to the public), so the board changes at its next poll and paired displays need no further access.
- **The competition file** lists states by name (`[[info_board_states]]`). A file with states makes them the competition's (the defaults stay); a file without keeps what the database has. `show_photos = false` of older files is "Nur Uhr".

A new block needs a value in `BoardBlock`, a migration for the block `CHECK`, and a label and renderer in the frontend. Considered: a free layout editor (far more than the event needs) and per-entry switches (every new block adds a column and a checkbox everywhere).
