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

describe("rankGroups", () => {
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
