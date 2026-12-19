/** Local presentation settings. Store references, never snapshots of research or credentials. */
import type { IconName } from "../../ui/icons";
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
  runFilter?: {
    view: "active" | "history";
    kind: string;
    state: string;
    project: string;
    query: string;
  };
};
export type Board = {
  id: string;
  name: string;
  projects: string[];
  tiles: Tile[];
};
export type Layout = { active: string; views: Board[] };
/** Starter views. A view saved under an older starter name, such as
 * Discovery, stays as the researcher left it and becomes their own view. */
const starters: Record<string, Kind[]> = {
  Today: ["attention", "schedule", "chats", "actions"],
  Activity: ["commits", "usage", "chats", "runs"],
  Automations: ["attention", "runs", "schedule"],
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
    name: id,
    projects: [],
    tiles: starters[id].map((k) => tile(k)),
  };
}
export const defaults = (): Layout => ({
  active: "Today",
  views: Object.keys(starters).map(starter),
});
export const isStarter = (id: string) =>
  Object.prototype.hasOwnProperty.call(starters, id);
/** A single remaining module can use the empty column until another is added. */
export function fullWidths(tiles: Tile[]) {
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
export async function dashboardKey() {
  const location = await storageClient.location();
  if (!location.activeDirectory)
    throw Error(location.error || "Research data folder unavailable.");
  return "pipeline.dashboard.v1." + location.activeDirectory;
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
            ![3, 5, 10].includes(t.rows) ||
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
            (t.query !== undefined && typeof t.query !== "string"),
        ),
    )
  )
    throw Error("This dashboard layout could not be read.");
  return data;
}
export function addToActive(data: Layout, item: Tile): Layout {
  return {
    ...data,
    views: data.views.map((b) =>
      b.id === data.active ? { ...b, tiles: [item, ...b.tiles] } : b,
    ),
  };
}
