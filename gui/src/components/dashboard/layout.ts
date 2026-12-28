/** Local presentation settings. Store references, never snapshots of research or credentials.
 *
 * Sections sit on a two-column grid. `wide` spans both columns and `rows`
 * sets the height: the stored values 3, 5 and 10 keep their old meaning for
 * earlier versions and here mean one, two and three grid rows. A section
 * keeps the size it was given. Only a fresh Today fits its contents. Layouts saved before sizes were
 * explicit let a lone half-width section fill its row; reading one marks
 * those sections wide once, so the page looks as it did. */
import type { IconName } from "../../ui/icons";
import { dashboardClient } from "../../lib/dashboardClient";
import { storageClient } from "../../lib/storageClient";

export const modules = {
  attention: ["Needs attention", "warning"],
  schedule: ["Schedule", "clock"],
  chats: ["Conversations", "assistant"],
  actions: ["Action items", "check"],
  commits: ["Commits", "history"],
  usage: ["Usage", "activity"],
  runs: ["Automations", "tasks"],
  discovery: ["Research discovery", "search"],
  projects: ["Projects", "folder"],
  pipeline: ["Paper pipeline", "manuscript"],
  writing: ["Writing progress", "notes"],
  reading: ["Reading queue", "book"],
  tasks: ["Tasks", "check"],
  citations: ["Citations", "link"],
  papers: ["New papers", "file"],
  deadlines: ["Deadlines", "clock"],
  code: ["Code runs", "code"],
  capture: ["Quick capture", "plus"],
  review: ["Weekly review", "history"],
} satisfies Record<string, [string, IconName]>;
export type Kind = keyof typeof modules;
export type Tile = {
  id: string;
  kind: Kind;
  scope: string;
  wide: boolean;
  rows: number;
  query?: string;
  archived?: boolean;
  /** Writing progress: words a day to count toward the streak. */
  goal?: number;
  /** Reading queue: a Zotero collection key, or "" for the whole library. */
  zotero?: string;
  /** New papers and Weekly review: the schedule of their weekly Automation. */
  automation?: string;
  runFilter?: {
    view: "active" | "history";
    kind: string;
    state: string;
    project: string;
    query: string;
  };
};
/** Whether a section shows only some of its items. A paper search's terms are
 * its subject, not a filter to clear. */
export const isFiltered = (item: Tile) =>
  !!(item.runFilter || item.archived || (item.query && item.kind !== "papers"));
export type Board = {
  id: string;
  name: string;
  projects: string[];
  tiles: Tile[];
  /** Absent in saved grids that predate content sizing. */
  fitContent?: boolean;
};
/** `sized` marks a layout whose section widths are explicit. */
export type Layout = { active: string; views: Board[]; sized?: boolean };
export type Height = 1 | 2 | 3;
const stored = [3, 5, 10];
export const heightOf = (item: Pick<Tile, "rows">): Height =>
  (stored.indexOf(item.rows) + 1 || 1) as Height;
export const rowsFor = (height: Height) => stored[height - 1];
/** How many entries a section lists at its height. */
export const limitOf = (item: Pick<Tile, "rows">) =>
  [3, 7, 12][heightOf(item) - 1];
export const sizeLabel = (item: Pick<Tile, "rows" | "wide">) => {
  const height = heightOf(item);
  return (
    (item.wide ? "Full width" : "Half width") +
    " · " +
    height +
    (height === 1 ? " row" : " rows")
  );
};
/** Starter views. A view saved under an older starter name, such as
 * Discovery, stays as the researcher left it and becomes their own view. */
const starters: Record<string, [Kind, Height?, boolean?][]> = {
  Today: [["attention"], ["schedule", 2], ["chats"], ["actions", 1, true]],
  Activity: [["commits", 2], ["usage"], ["runs"], ["chats", 1, true]],
  Automations: [["attention"], ["runs", 2], ["schedule"]],
};
export const tile = (kind: Kind, scope = "follow"): Tile => ({
  id: crypto.randomUUID(),
  kind,
  scope,
  wide: kind === "discovery",
  rows: 3,
});
export function starter(id: string): Board {
  return {
    id,
    name: id === "Activity" ? "Recent work" : id,
    ...(id === "Today" && { fitContent: true }),
    projects: [],
    tiles: starters[id].map(([kind, height = 1, wide = false]) => ({
      ...tile(kind),
      rows: rowsFor(height),
      wide,
    })),
  };
}
export const defaults = (): Layout => ({
  active: "Today",
  views: Object.keys(starters).map(starter),
  sized: true,
});
export const isStarter = (id: string) =>
  Object.prototype.hasOwnProperty.call(starters, id);
/** The widths an unsized layout showed: a half-width section with no
 * half-width neighbor filled its row. */
function earlierWidths(tiles: Tile[]) {
  let second = false;
  return tiles.map((item, i) => {
    const full = item.wide || (!second && (!tiles[i + 1] || tiles[i + 1].wide));
    second = !full && !second;
    return full;
  });
}
export function move<T>(items: T[], from: number, to: number) {
  const copy = items.slice();
  if (from >= 0 && from < copy.length && to >= 0 && to < copy.length)
    copy.splice(to, 0, ...copy.splice(from, 1));
  return copy;
}
/** Where this computer keeps the Dashboard: under the identity in the research
 * data folder, so that moving the folder keeps it. A Dashboard saved under the
 * folder's path, as before, is adopted by the first library opened there and
 * left where it was; another library in that folder later has its own. */
export async function dashboardKey() {
  const location = await storageClient.location();
  if (!location.activeDirectory)
    throw Error(location.error || "Research data folder unavailable.");
  const earlier = "pipeline.dashboard.v1." + location.activeDirectory;
  const library = await dashboardClient.library();
  if (!library) return earlier;
  const key = "pipeline.dashboard.v1.library:" + library;
  const adopter = earlier + ".library";
  if ((localStorage.getItem(adopter) ?? library) !== library) return key;
  for (const part of ["", ".plan"]) {
    const saved = localStorage.getItem(earlier + part);
    if (saved === null) continue;
    if (localStorage.getItem(key + part) === null)
      localStorage.setItem(key + part, saved);
    localStorage.setItem(adopter, library);
  }
  return key;
}
export function readLayout(key: string): Layout {
  const raw = localStorage.getItem(key);
  if (!raw) return defaults();
  const data: Layout = JSON.parse(raw);
  const valid = (id: unknown) => typeof id === "string" && id.length > 0;
  const unique = (rows: { id: string }[]) =>
    new Set(rows.map((r) => r.id)).size === rows.length;
  if (
    !Array.isArray(data?.views) ||
    !data.views.some((b) => b.id === data.active) ||
    !unique(data.views) ||
    data.views.some(
      (b) =>
        !valid(b.id) ||
        !valid(b.name) ||
        !Array.isArray(b.projects) ||
        !b.projects.every(valid) ||
        !Array.isArray(b.tiles) ||
        !unique(b.tiles) ||
        b.tiles.some(
          (t) =>
            !valid(t.id) ||
            !Object.prototype.hasOwnProperty.call(modules, t.kind) ||
            !valid(t.scope) ||
            !stored.includes(t.rows) ||
            typeof t.wide !== "boolean" ||
            (t.runFilter !== undefined &&
              (!t.runFilter ||
                !["history", "active"].includes(t.runFilter.view) ||
                ![
                  t.runFilter.kind,
                  t.runFilter.state,
                  t.runFilter.project,
                  t.runFilter.query,
                ].every((v) => typeof v === "string"))) ||
            (t.query !== undefined && typeof t.query !== "string") ||
            (t.goal !== undefined &&
              !(Number.isInteger(t.goal) && t.goal > 0 && t.goal <= 100000)) ||
            (t.zotero !== undefined &&
              (typeof t.zotero !== "string" || t.zotero.length > 64)) ||
            (t.automation !== undefined &&
              (typeof t.automation !== "string" ||
                !t.automation ||
                t.automation.length > 128)),
        ),
    )
  )
    throw Error("This dashboard layout could not be read.");
  if (data.sized) return data;
  return {
    ...data,
    sized: true,
    views: data.views.map((b) => {
      const full = earlierWidths(b.tiles);
      return { ...b, tiles: b.tiles.map((t, i) => ({ ...t, wide: full[i] })) };
    }),
  };
}
export function addToActive(data: Layout, item: Tile): Layout {
  return {
    ...data,
    views: data.views.map((b) =>
      b.id === data.active
        ? { ...b, fitContent: undefined, tiles: [item, ...b.tiles] }
        : b,
    ),
  };
}
