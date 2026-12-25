import { describe, expect, it } from "vitest";
import { GROUP_KEEP, indexEntry, rankGroups } from "./searchRanking";
import type { SearchEntry } from "../components/app/searchCatalog";

const entry = (id: string, patch: Partial<SearchEntry> = {}): SearchEntry => ({
  id,
  label: id,
  hint: "",
  group: "Files",
  run: () => {},
  ...patch,
});
const rank = (entries: SearchEntry[], query: string, options = {}) =>
  rankGroups([entries.map(indexEntry)], {
    query,
    groupOrder: ["Projects"],
    keep: () => true,
    ...options,
  });

/** The ranking app search began with: sort every match, then group them. */
function sortEverything(
  entries: SearchEntry[],
  query: string,
  groupOrder: string[],
) {
  const needle = query.toLocaleLowerCase().trim();
  const place = (group: string) =>
    groupOrder.includes(group) ? groupOrder.indexOf(group) : 9;
  const score = ({ entry, label }: ReturnType<typeof indexEntry>) =>
    entry.order
      ? 0
      : (label === needle ? 100 : label.startsWith(needle) ? 40 : 0) +
        (entry.current ? 10 : 0);
  const text = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);
  const sorted = entries
    .map(indexEntry)
    .filter(
      ({ entry, haystack }) =>
        entry.matchedQuery === needle ||
        needle.split(/\s+/).every((term) => haystack.includes(term)),
    )
    .sort(
      (a, b) =>
        (needle
          ? 0
          : place(a.entry.group) - place(b.entry.group) ||
            (b.entry.updated ?? 0) - (a.entry.updated ?? 0)) ||
        score(b) - score(a) ||
        (a.entry.order ?? 0) - (b.entry.order ?? 0) ||
        text(a.label, b.label) ||
        text(a.entry.hint, b.entry.hint) ||
        text(a.entry.id, b.entry.id),
    )
    .map(({ entry }) => entry);
  return [...new Set(sorted.map((entry) => entry.group))].map((group) => {
    const all = sorted.filter((entry) => entry.group === group);
    return {
      group,
      ids: all.slice(0, GROUP_KEEP).map((entry) => entry.id),
      total: all.length,
    };
  });
}

describe("rankGroups", () => {
  it("gives the rows and order that sorting every match gives", () => {
    let seed = 7;
    const next = (below: number) =>
      (seed = (seed * 48271) % 2147483647) % below;
    const words = ["Wage", "wages", "panel", "État", "estimate", "e", "09"];
    const word = () => words[next(words.length)];
    const groups = ["Files", "Files", "Files", "Projects", "Messages", "Notes"];
    const entries = Array.from({ length: 3000 }, (_, i) => {
      const group = groups[next(groups.length)];
      return entry(`${next(1000)}:${i}`, {
        group,
        label: [word(), word(), next(40)].slice(next(3)).join(" "),
        hint: word(),
        text: next(2) ? `${word()}/${word()}` : undefined,
        current: next(5) === 0,
        updated: next(3) ? next(50) : undefined,
        ...(group === "Messages"
          ? { matchedQuery: "wage", order: 1 + next(300) }
          : {}),
      });
    });
    const groupOrder = ["Projects", "Files"];
    for (const query of [
      "",
      "w",
      "wage",
      " WAGE ",
      "é",
      "e wage",
      "09 p",
      "zz",
    ])
      expect(
        rank(entries, query, { groupOrder }).map(({ group, items, total }) => ({
          group,
          ids: items.map((item) => item.id),
          total,
        })),
      ).toEqual(sortEverything(entries, query, groupOrder));
  });

  it("puts exact and opening matches first, then the alphabet", () => {
    const [group] = rank(
      [
        entry("b wages.do"),
        entry("wages.do"),
        entry("a wages.do"),
        entry("wages"),
        entry("jobs"),
      ],
      "Wages",
    );
    expect(group.items.map((item) => item.id)).toEqual([
      "wages",
      "wages.do",
      "a wages.do",
      "b wages.do",
    ]);
  });

  it("leads with the group whose best match is best and counts every match", () => {
    const files = Array.from({ length: GROUP_KEEP + 50 }, (_, i) =>
      entry(`file ${String(i).padStart(4, "0")}`),
    ).reverse();
    const groups = rank(
      [...files, entry("p", { group: "Projects", label: "file" })],
      "file",
    );
    expect(groups.map((group) => group.group)).toEqual(["Projects", "Files"]);
    expect(groups[1].total).toBe(GROUP_KEEP + 50);
    expect(groups[1].items).toHaveLength(GROUP_KEEP);
    expect(groups[1].items[0].id).toBe("file 0000");
    expect(groups[1].items.at(-1)!.id).toBe("file 0199");
  });

  it("keeps the order a content search gave and leaves out what it repeats", () => {
    const [group] = rank(
      [
        entry("z", { matchedQuery: "tax", order: 1 }),
        entry("a", { matchedQuery: "tax", order: 2 }),
        entry("tax.do"),
      ],
      "tax",
      { hidden: (item: SearchEntry) => item.id === "tax.do" },
    );
    expect(group.items.map((item) => item.id)).toEqual(["z", "a"]);
  });

  it("ranks 60,000 files for one letter well within a key press", () => {
    const entries = Array.from({ length: 60_000 }, (_, i) =>
      entry(`file:${i}`, {
        label: `estimate_${(i * 7919) % 60_000}.do`,
        hint: "Minimum wage",
        text: `code/analysis/estimate_${i}.do`,
      }),
    ).map(indexEntry);
    const started = performance.now();
    const [group] = rankGroups([entries], {
      query: "e",
      groupOrder: [],
      keep: () => true,
    });
    // Sorting every match took half a second or more.
    expect(performance.now() - started).toBeLessThan(250);
    expect(group.total).toBe(60_000);
  });
});
