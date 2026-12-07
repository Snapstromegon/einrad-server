# Audio setup: shared outputs, DB-held live state, scenes and pluggable mixer backends

The server configures every native player's audio from one admin view, **Audio setup**: which physical channels exist, which named **outputs** the music plays on, how loud each is, and what the audio interface's own mixer does (for example, mute the host mic while act music plays). This replaces the single global volume of `src/player/mod.rs`; no earlier ADR covers players.

## Decisions

**Outputs are global, bindings are per player.** An **Output** is a named mono or stereo destination ("Act", "Mono fill") shared by every player. An **Output binding** maps an output to physical channels of one player's device, so remapping "Act" for a new interface touches one binding, and the same output bound in two players means either can be switched to without reconfiguring. A **Mixer target** (a named mic mute or mix level) follows the same split: global name, per-player **Mixer binding** to a vendor control.

**Routing is many-to-many.** A **Routing entry** sends a **Source kind** (act music, other music, announcement) to an output with a gain in dB, and a source kind has a list of entries, so act music can play on 3+4 (stereo) and on 5 (mono) at once. A stereo source on a mono output is down-mixed (L+R, about -3 dB each); a mono source on a stereo output plays on both sides. Songs never carry routing.

**The player reports its hardware.** A native player (Server or Cli kind) sends a `Capabilities` message on connect and whenever its device inventory changes (it re-polls every few seconds, because cpal has no hotplug events): devices, channel counts, sample rates, and the controllable targets of its mixer backend. The server persists the last report so the view works offline. One device per player for now.

**Mixer control is a trait, Linux first.** A `MixerBackend` trait lists controllable targets and reads and writes them, one implementation per interface type. The first is ALSA controls, with the Focusrite Scarlett 4th gen as reference device. Backends run in the player, never in the server. Mixer control is Linux-only; other systems still get routing and output volume. The Behringer XR18 is deferred: its control protocol (OSC) runs over the network, not USB, and fits the same trait later.

**Web players have one built-in output.** A Web player is a browser stereo output with no channel control; it appears as the built-in output "Browser", plays every source kind, and can be muted or levelled, including by scenes. It has no bindings or mixer.

**Scenes are global sets of levels and mutes.** A **State scene** applies automatically per playback state (idle, act music, other music, announcement); the act scene ships as an exclusive allow-list, so everything it does not list is muted. A **Manual scene** is triggered by hand and replaces the state scene as a whole (no overlay); any change of playback state cancels it, so the act allow-list always wins. A scene holds levels and mutes only, never routing, and has a ramp (default 100 ms). A player applies the targets it can resolve and the view shows which it lacks.

**Live state is in the database.** Current output levels and mutes and the active manual scene are stored; the server derives the effective levels and pushes them to the active player on every change and on reconnect. This keeps several server instances sharing only the database. Level and mute apply live; a changed channel map applies at the next cue, because rebuilding the output stream mid-song drops audio.

**Failure keeps the hardware as it is.** When the saved setup doesn't fit the hardware (channel missing, device gone), the player falls back to the default stereo output and reports a persistent "setup not applied" status. When the player is lost, the interface keeps its last state, a muted mic stays muted, and the view flags the state as possibly stale; on reconnect the player re-applies the current state scene.

**Permissions.** Editing the setup (outputs, bindings, targets, scenes) needs a new `ConfigureMusic` permission, held by the same roles as `ControlMusic` for now. Live level, mute and manual scenes need only `ControlMusic`.

## Not built

- **Synchronized playback on several players.** One player stays active, as the hub does today; outputs shared between players only save reconfiguring. Two separate sound cards drift (about 20-50 ppm) and carry unequal buffer latency, so a scheduled start plus a per-player latency offset would be a separate decision.
- **Capturing or mixing inputs in the player.** Microphones live in the interface's own mixer; the player only sets their level there.
- **Scene overlays, custom triggers and several devices per player.**

## Concepts

```mermaid
flowchart LR
  subgraph Global
    SK[Source kind] --> RE[Routing entry] --> O[Output]
    S[Scene] --> O
    S --> MT[Mixer target]
  end
  subgraph PerPlayer[Per player]
    P[Player] --> D[Device and channels] --> OB[Output binding]
    MB[Mixer backend] --> MX[Mixer binding]
  end
  OB --> O
  MX --> MT
```
