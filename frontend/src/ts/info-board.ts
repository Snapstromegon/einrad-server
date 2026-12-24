// Info board states (ADR 0041): what the blocks show and which of them are on
// screen. Pure helpers, so the unit tests can import them without a DOM.
import type { schemas } from "./apiClient";
import {
  blockOf,
  customOf,
  currentTimeplanBreak,
  currentTimeplanEntry,
  nextTimeplanEntry,
  slotItem,
  slotStart,
  startCategory,
  startName,
} from "./utils";

type Block = schemas.BoardBlock;

/** Every block, in the order the editor offers them. */
export const BLOCK_LABELS: Record<Block, string> = {
  clock: "Uhr",
  countdown: "Countdown bis zum Ende",
  next_item: "Nächster Punkt",
  random_photos: "Zufällige Fotos",
  award: "Siegerehrung",
  break_image: "Pausenbild",
};

/** The blocks that fill the picture area; the others are lines of text. */
export const PICTURE_BLOCKS: ReadonlySet<Block> = new Set([
  "random_photos",
  "award",
  "break_image",
]);

/** Which blocks have something to show; the rest always have. */
export type Content = Partial<
  Record<"countdown" | "next_item" | "random_photos" | "award", boolean>
>;

/**
 * The blocks on screen, in the state's order: those with something to show,
 * or the clock. With the ceremony also listed, the break image only stands in
 * for it, inside its block.
 */
export const visibleBlocks = (
  blocks: readonly Block[],
  content: Content,
): Block[] => {
  const fallback = blocks.includes("break_image");
  const shown = blocks.filter((block) => {
    switch (block) {
      case "break_image":
        return !blocks.includes("award");
      case "award":
        return fallback || !!content.award;
      case "countdown":
      case "next_item":
      case "random_photos":
        return !!content[block];
      case "clock":
        return true;
    }
  });
  return shown.length ? shown : ["clock"];
};

/**
 * The visible blocks plus the random photos, which stay mounted without any
 * so they are asked again. Always in the state's order: moving a block's node
 * would stop the ceremony's slideshow.
 */
export const mountedBlocks = (
  blocks: readonly Block[],
  visible: readonly Block[],
): Block[] =>
  [...new Set([...blocks, ...visible])].filter(
    (block) => visible.includes(block) || block === "random_photos",
  );

/**
 * The block a rotation shows after `current`: the next of `visible` in the
 * state's order, also if `current` just lost its content.
 */
export const nextBlock = (
  blocks: readonly Block[],
  visible: readonly Block[],
  current: Block | undefined,
): Block => {
  const from = current ? blocks.indexOf(current) + 1 : 0;
  const order = [...blocks.slice(from), ...blocks.slice(0, from)];
  return (
    order.find((block) => visible.includes(block)) ?? visible[0] ?? "clock"
  );
};

/** The state of the running custom entry or break. */
export const runningBoardState = (timeplan: schemas.Timeplan) =>
  currentTimeplanBreak(timeplan)?.info_board ??
  customOf(currentTimeplanEntry(timeplan))?.info_board;

/** What comes after the running custom entry or break. */
export const nextItemName = (timeplan: schemas.Timeplan) => {
  const entry = currentTimeplanEntry(timeplan);
  const pause = currentTimeplanBreak(timeplan);
  if (pause) {
    const slots = blockOf(entry)?.slots ?? [];
    const next = slots
      .slice(slots.findIndex((slot) => slotItem(slot) === pause) + 1)
      .find((slot) => slotItem(slot).status === "Planned");
    if (next) {
      const start = slotStart(next);
      return "Break" in next
        ? next.Break.label
        : start && (startName(start) || startCategory(start));
    }
  }
  const following = nextTimeplanEntry(timeplan);
  return customOf(following)?.label ?? blockOf(following)?.description;
};

/** The default states, whose names the server keeps. */
export const DEFAULT_ENTRY_STATE = "Siegerehrung";
export const DEFAULT_BREAK_STATE = "Countdown";
