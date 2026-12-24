import { dayKey, formatDay } from "./utils";

/** A heat as far as the timeplan cares: its name and categories. */
export interface HeatCategories {
  name: string;
  categories: string[];
}

/** A heat whose categories run on several days, with those days. */
export interface HeatOnSeveralDays {
  name: string;
  /** The days, sorted, e.g. "2027-06-05". */
  days: string[];
}

/**
 * The heats whose categories run on different days (HEAT-4): a heat runs as
 * its categories' blocks, which should share a day so its acts are ranked
 * together. `categoryDays` gives the days of each category's blocks;
 * categories without a block don't count.
 */
export const heatsOnSeveralDays = (
  heats: HeatCategories[],
  categoryDays: Map<string, string[]>,
): HeatOnSeveralDays[] =>
  heats.flatMap((heat) => {
    const days = [
      ...new Set(heat.categories.flatMap((c) => categoryDays.get(c) ?? [])),
    ].sort();
    return days.length > 1 ? [{ name: heat.name, days }] : [];
  });

/**
 * `heatsOnSeveralDays` from the categories and the timeplan's entries with
 * the start each is planned at.
 */
export const splitHeats = (
  categories: Iterable<{ name: string; heat?: string | null }>,
  entries: { category?: string | null; start?: string | null }[],
): HeatOnSeveralDays[] => {
  const heats = new Map<string, string[]>();
  for (const category of categories) {
    if (category.heat) {
      heats.set(category.heat, [
        ...(heats.get(category.heat) ?? []),
        category.name,
      ]);
    }
  }
  const days = new Map<string, string[]>();
  for (const { category, start } of entries) {
    if (category && start) {
      days.set(category, [...(days.get(category) ?? []), dayKey(start)]);
    }
  }
  return heatsOnSeveralDays(
    [...heats].map(([name, categories]) => ({ name, categories })),
    days,
  );
};

/** The words of the warning about split heats, behind their count. */
export const splitHeatsText = (split: HeatOnSeveralDays[]) => ({
  label: `${split.length === 1 ? "Vorlaufklasse" : "Vorlaufklassen"} an mehreren Tagen`,
  title: `Die Kategorien einer Vorlaufklasse sollten am selben Tag laufen, damit ihre Küren zusammen gewertet werden:\n${split
    .map(
      (heat) =>
        `${heat.name}: ${heat.days.map((day) => formatDay(day)).join(", ")}`,
    )
    .join("\n")}`,
});

/** A heat as far as skipping its Vorlauf cares. */
export interface HeatSkip {
  name: string;
  skip: boolean;
  /** The finals whose slots it fills (by id); at most one. */
  finals: { id: string }[];
}

/**
 * The skipped heats whose final isn't in the timeplan (#344): their acts
 * can't start directly in it, so they stay in their categories' blocks.
 */
export const skippedWithoutPlannedFinal = (
  heats: HeatSkip[],
  /** The ids of the finals that are in the timeplan. */
  plannedFinals: Set<string>,
): string[] =>
  heats
    .filter(
      (heat) =>
        heat.skip && !heat.finals.some((final) => plannedFinals.has(final.id)),
    )
    .map((heat) => heat.name);

/**
 * The categories that belong to no heat (GRP-1): only a hint, so a category
 * can be created before its heat.
 */
export const categoriesWithoutHeat = (
  categories: { name: string; heat?: string | null }[],
): string[] =>
  categories.filter((category) => !category.heat).map((c) => c.name);
