# The award ceremony has groups, places and one screen step

No result is stored anywhere else (#235), so the ceremony keeps its own: **award groups**, their acts as entries of the song queue, and a hand-entered **place** per entry. Place and order belong to the entry, not the act, since an act can win its category and a final with different places. Default groups remember their category or final, so taking them over again adds only what is missing.

What the info board shows is **one row** (`award_display`): the running custom entry or break it was chosen in, a group, and an entry or none (the group's title). No row is "Siegerehrung". It survives a restart, and it is deleted when the timeplan leaves the entry or the shown group or entry is deleted.

- **"Weiter" sends what it saw** (`from`) and what it wants to show (`to`); if the screen no longer shows `from`, nothing happens. So two people pressing at once, or a repeated request, advance one step.
- **A group is `done`** once its last place was shown; "Weiter" from "Siegerehrung" goes to the first group that isn't and has places.
- **The board gets only what is shown now.** Results are announced at the ceremony (German concept 5.1): no upcoming place or name is in a board response, and places are readable only by those who enter them or run the ceremony. What the event settings turn off isn't sent either.
- **A shown step takes over the whole main area**, whatever the state's mode, so no rotation moves it away. The state's sidebar switch applies, and without the break image among its blocks no step shows it: an act without photos then has no picture. An act with nothing to show (place and names switched off, no photo) leaves the group's title standing, with the break image if the state has it.
- **The jury lead enters places** but controls neither screen nor music.

Showing stays independent of playback. Photos of a song outside the groups can no longer be put on the board.

The board animates a change of *what* it shows (`boardKey`), with one element (`cup-transition`) that keeps the old content only for its exit.
