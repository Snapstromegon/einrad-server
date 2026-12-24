# The player hub acts first and stores afterwards

Players, selection, loaded songs, volume and the music controls' own playback are in the database, so a restart keeps them (#630, steps 1–3 of the design; the Kürfotos choice already was, ADR 0043). The process still works from its memory: a command changes it and reaches the player, and a background task then writes the whole state in one transaction. So no command waits for the write, a failing database stops no music, and concurrent commands can't lose each other's change. The price: a crash within about a quarter second of a change loses that change, and the database is **not** the truth between servers. Routing commands between servers (step 4) needs that, and will have to change this.

- **Only what would change is written.** A playing song is stored as position and time. A report within 2 s of where that predicts is not written, so a smaller jump is lost in a restart. The state is written once it stopped changing for a quarter second, so of a dragged volume slider only the final value is, and commands rarely wait for SQLite's lock.
- **Whether a player is connected is not stored**: it is an open socket. So the design's connection claim and lease are left out until a second server exists. After a start every stored player is away and is removed after the reconnect grace, deselecting it, also when the database was copied from another server.
- **What a returning player plays beats the stored song.** It gets no song until its first report. If it then plays or is paused mid-song, nothing is loaded over it; a different stored song waits for it to stop. Restoring never sends "play".
- **The server player's audio ends with the process**, so it comes back stopped, known by its kind.
- **A database swapped under a running server** (`reload_db`, restoring a backup) is overwritten with the server's own players and selection.
- **Playback commands to an away player are refused** instead of lost.
