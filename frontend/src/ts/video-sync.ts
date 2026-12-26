/** How far a board's video may be off before it jumps, in seconds. */
export const MAX_DRIFT = 1;

/** The hall's video as last asked, with `performance.now()` of the answer. */
export interface HallPlayback {
  act_id: string;
  version: string;
  position: number;
  playing: boolean;
  receivedAt: number;
}

/** Where the video is now: it goes on since the answer while it plays. */
export const videoTarget = (playback: HallPlayback, now: number) =>
  playback.position +
  (playback.playing ? Math.max(0, now - playback.receivedAt) / 1000 : 0);

export const needsSeek = (current: number, target: number) =>
  Math.abs(current - target) > MAX_DRIFT;

/** The act whose video the board loads ahead: the next one not yet playing. */
export const nextVideoAct = <
  T extends {
    id: string;
    act_format: string;
    hall_video: string;
    status: string;
  },
>(
  acts: T[],
  playing?: string,
) =>
  acts.find(
    (act) =>
      act.id !== playing &&
      act.act_format === "video" &&
      act.hall_video === "ready" &&
      act.status !== "Ended",
  );
