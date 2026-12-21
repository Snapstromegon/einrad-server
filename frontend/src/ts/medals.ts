// What the medals view (cup-view-admin-medals) counts and prints: medal
// stickers for the podium of each category and trophies for the finals. Pure
// helpers, so the unit tests can import them without a DOM.
import type { schemas } from "./apiClient";
import { type ActType, isGroupActType } from "./utils";

/** Stickers on one A4 sheet: 5 columns × 13 rows. */
export const STICKERS_PER_SHEET = 65;
/** Medals are for the first three places. */
export const PODIUM = 3;

/** The competition's settings for which places get a trophy. */
export type AwardSettings = Pick<
  schemas.Competition,
  | "trophy_places"
  | "trophy_winners_get_medal"
  | "replacements_get_medal"
  | "finals_get_certificates"
>;

export interface MedalCategory {
  name: string;
  /** Text on the stickers: the description, or the name without one. */
  label: string;
  starts: number;
  /**
   * Fewest and most riders of one start with a medal: with
   * `replacements_get_medal` replacements included.
   */
  minPerStart: number;
  maxPerStart: number;
  /**
   * Medals per place (gold, silver, bronze). Any start may win, so each
   * color counts the riders of the largest start.
   */
  medals: number[];
  /** One per rider of every start, replacements included. */
  certificates: number;
  /**
   * Trophies per place. A group category counts its group final's
   * trophies: each start on a trophy place gets one, besides the riders'
   * medals. Singles and pairs get theirs in the finals (see `finalAwards`).
   */
  trophies: number[];
}

export const sum = (counts: number[]) =>
  counts.reduce((total, n) => total + n, 0);

/** `count` for each of the first `places` podium places, 0 for the rest. */
const perPlace = (places: number, count: number) =>
  Array.from({ length: PODIUM }, (_, place) => (place < places ? count : 0));

/** What medals and trophies show: the description, or the name without one. */
const labelOf = (item: { name: string; description?: string | null }) =>
  item.description || item.name;

export const summarizeMedals = (
  categories: Pick<schemas.Category, "name" | "description" | "act_type">[],
  acts: Pick<schemas.StartlistAct, "category" | "participants">[],
  settings: AwardSettings,
) => {
  const actsByCategory = new Map<string, typeof acts>();
  for (const act of acts) {
    if (act.category) {
      actsByCategory.set(act.category, [
        ...(actsByCategory.get(act.category) ?? []),
        act,
      ]);
    }
  }
  // Categories in their order; unknown ones (shouldn't happen) at the end.
  const names = [
    ...categories.map((c) => c.name),
    ...[...actsByCategory.keys()].filter(
      (name) => !categories.some((c) => c.name === name),
    ),
  ];
  const labels = new Map(categories.map((c) => [c.name, labelOf(c)]));
  const groupCategories = new Set(
    categories.filter((c) => isGroupActType(c.act_type)).map((c) => c.name),
  );

  return names.map((name): MedalCategory => {
    const categoryActs = actsByCategory.get(name) ?? [];
    const riders = categoryActs
      .map(
        (act) =>
          act.participants.filter(
            (p) => settings.replacements_get_medal || !p.is_replacement,
          ).length,
      )
      .sort((a, b) => b - a);
    return {
      name,
      label: labels.get(name) ?? name,
      starts: categoryActs.length,
      minPerStart: riders.at(-1) ?? 0,
      maxPerStart: riders[0] ?? 0,
      medals: perPlace(categoryActs.length, riders[0] ?? 0),
      certificates: sum(categoryActs.map((act) => act.participants.length)),
      trophies: perPlace(
        groupCategories.has(name)
          ? Math.min(settings.trophy_places, categoryActs.length)
          : 0,
        1,
      ),
    };
  });
};

/** A row of the medals view whose medals get a sticker each. */
interface Stickered {
  label: string;
  medals: number[];
}

/** Sheets (1-based) a row's stickers are printed on. */
export interface SheetRange {
  firstSheet: number;
  lastSheet: number;
}

/**
 * Adds the sheets (1-based) each row's stickers are printed on, after
 * `before` stickers of earlier rows.
 */
export const withSheets = <T extends Stickered>(rows: T[], before = 0) => {
  let printed = before;
  return rows.map((row): T & SheetRange => {
    const first = printed;
    printed += sum(row.medals);
    return {
      ...row,
      firstSheet: Math.floor(first / STICKERS_PER_SHEET) + 1,
      lastSheet: Math.floor((printed - 1) / STICKERS_PER_SHEET) + 1,
    };
  });
};

/** All stickers in print order, split into sheets of 65. */
export const sheetsOf = (rows: Stickered[]) => {
  const stickers = rows.flatMap((row) =>
    Array.from({ length: sum(row.medals) }, () => row.label),
  );
  const sheets: string[][] = [];
  for (let i = 0; i < stickers.length; i += STICKERS_PER_SHEET) {
    sheets.push(stickers.slice(i, i + STICKERS_PER_SHEET));
  }
  return sheets;
};

/** Every trophy to order, e.g. "1. Platz Einzel Männlich Junior Expert". */
export const trophyList = (rows: { label: string; trophies: number[] }[]) =>
  rows.flatMap((row) =>
    row.trophies.flatMap((count, place) =>
      count ? [{ title: `${place + 1}. Platz ${row.label}`, count }] : [],
    ),
  );

/**
 * Trophies and medals per start of a final: one per rider. Group finals
 * are left out of `finalAwards`, their category counts them.
 */
const ridersPerStart = (actType: ActType) => (actType === "pair" ? 2 : 1);

export interface FinalAwards {
  name: string;
  /** The description, or the name without one. */
  label: string;
  /** Trophies per place. */
  trophies: number[];
  /** Medals per place (gold, silver, bronze). */
  medals: number[];
  /** One per rider of every slot, with `finals_get_certificates`. */
  certificates: number;
}

/**
 * Every rider of the trophy places gets a trophy; the other podium places,
 * and with `trophy_winners_get_medal` the trophy places too, get medals. A
 * final with several slot groups (e.g. U17–U21 and U23+) is one ranking.
 * The slots are reserved before the event, so this is known in advance.
 */
export const finalAwards = (
  finals: Pick<
    schemas.Final,
    "name" | "description" | "act_type" | "slot_groups"
  >[],
  settings: AwardSettings,
) =>
  // A group final has one placeholder slot and its groups start directly
  // in it (ADR 0015); the group category knows how many there are.
  finals
    .filter((final) => !isGroupActType(final.act_type))
    .map((final): FinalAwards => {
      const slots = final.slot_groups.reduce((total, g) => total + g.count, 0);
      const riders = ridersPerStart(final.act_type);
      const trophyPlaces = Math.min(settings.trophy_places, slots);
      const medalled = perPlace(slots, riders);
      return {
        name: final.name,
        label: labelOf(final),
        trophies: perPlace(trophyPlaces, riders),
        medals: settings.trophy_winners_get_medal
          ? medalled
          : medalled.map((n, place) => (place < trophyPlaces ? 0 : n)),
        certificates: settings.finals_get_certificates ? slots * riders : 0,
      };
    });
