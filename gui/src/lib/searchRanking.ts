/** Ranking for app search. A few projects can list tens of thousands of files,
 * and this runs on every key, so each group keeps only its best rows instead
 * of sorting every match. */
import type {
  IndexedEntry,
  SearchEntry,
} from "../components/app/searchCatalog";

/** Rows a group keeps. "Show all" lists at most these. */
export const GROUP_KEEP = 200;

interface Ranked {
  entry: SearchEntry;
  label: string;
  rank: number;
  score: number;
}

export interface RankedGroup {
  group: string;
  /** The best matches, best first, at most `GROUP_KEEP`. */
  items: SearchEntry[];
  /** How many matched. */
  total: number;
}

const order = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);

export function indexEntry(entry: SearchEntry): IndexedEntry {
  return {
    entry,
    label: entry.label.toLocaleLowerCase(),
    haystack:
      `${entry.label} ${entry.hint} ${entry.text ?? ""}`.toLocaleLowerCase(),
  };
}

/** The best matches for `query`, by group, the group with the best one first. */
export function rankGroups(
  sources: readonly IndexedEntry[][],
  {
    query,
    groupOrder,
    keep,
    hidden,
  }: {
    query: string;
    /** Which group leads while nothing is typed. */
    groupOrder: readonly string[];
    /** Whether an entry is in the chosen scope and types. */
    keep: (entry: SearchEntry) => boolean;
    /** Leaves out a match that another source already shows. */
    hidden?: (entry: SearchEntry) => boolean;
  },
): RankedGroup[] {
  const needle = query.toLocaleLowerCase().trim();
  const terms = needle.split(/\s+/);
  const compare = (a: Ranked, b: Ranked) =>
    (!needle
      ? a.rank - b.rank || (b.entry.updated || 0) - (a.entry.updated || 0)
      : 0) ||
    b.score - a.score ||
    (a.entry.order ?? 0) - (b.entry.order ?? 0) ||
    order(a.label, b.label) ||
    order(a.entry.hint, b.entry.hint) ||
    order(a.entry.id, b.entry.id);
  const groups = new Map<string, { best: Ranked[]; total: number }>();
  for (const source of sources)
    for (const { entry, label, haystack } of source) {
      if (
        entry.matchedQuery !== needle &&
        !terms.every((term) => haystack.includes(term))
      )
        continue;
      if (!keep(entry)) continue;
      let group = groups.get(entry.group);
      if (!group) groups.set(entry.group, (group = { best: [], total: 0 }));
      const at = groupOrder.indexOf(entry.group);
      const next: Ranked = {
        entry,
        label,
        rank: at < 0 ? 9 : at,
        // A message matched by its text, so its conversation's title does not
        // move it ahead of a newer message.
        score: entry.order
          ? 0
          : (label === needle ? 100 : label.startsWith(needle) ? 40 : 0) +
            (entry.current ? 10 : 0),
      };
      const { best } = group;
      const full = best.length >= GROUP_KEEP;
      if (full && compare(next, best[best.length - 1]) >= 0) {
        group.total++;
        continue;
      }
      if (hidden?.(entry)) continue;
      group.total++;
      let low = 0;
      let high = best.length;
      while (low < high) {
        const middle = (low + high) >> 1;
        if (compare(next, best[middle]) < 0) high = middle;
        else low = middle + 1;
      }
      best.splice(low, 0, next);
      if (full) best.pop();
    }
  return [...groups]
    .filter(([, { best }]) => best.length > 0)
    .sort(([, a], [, b]) => compare(a.best[0], b.best[0]))
    .map(([group, { best, total }]) => ({
      group,
      items: best.map(({ entry }) => entry),
      total,
    }));
}
