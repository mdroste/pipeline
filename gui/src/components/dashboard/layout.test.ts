import { afterEach, expect, it } from "vitest";
import {
  defaults,
  heightOf,
  limitOf,
  readLayout,
  rowsFor,
  sizeLabel,
  starter,
  tile,
} from "./layout";
import { keySize, snapHeight, snapWide } from "./arrange";

const key = "pipeline.dashboard.v1./layout-test";
afterEach(() => localStorage.clear());

it("keeps how an unsized layout looked by marking row-filling sections wide once", () => {
  const data = defaults();
  delete data.sized;
  data.views[0].tiles = data.views[0].tiles.map((t) => ({
    ...t,
    wide: false,
    rows: 3,
  }));
  data.views[2].tiles = ["attention", "runs", "schedule"].map((kind) =>
    tile(kind as "attention"),
  );
  localStorage.setItem(key, JSON.stringify(data));
  const read = readLayout(key);
  expect(read.sized).toBe(true);
  expect(read.views[0].tiles.map((t) => t.wide)).toEqual([
    false,
    false,
    false,
    false,
  ]);
  expect(read.views[2].tiles.map((t) => t.wide)).toEqual([false, false, true]);

  // Once sized, a lone half-width section stays half width.
  read.views[2].tiles[2].wide = false;
  localStorage.setItem(key, JSON.stringify(read));
  expect(readLayout(key).views[2].tiles[2].wide).toBe(false);
});

it("stores heights in the earlier row values and lists more entries in taller sections", () => {
  expect([3, 5, 10].map((rows) => heightOf({ rows }))).toEqual([1, 2, 3]);
  expect(([1, 2, 3] as const).map(rowsFor)).toEqual([3, 5, 10]);
  expect([3, 5, 10].map((rows) => limitOf({ rows }))).toEqual([3, 7, 12]);
  expect(sizeLabel({ wide: true, rows: 5 })).toBe("Full width · 2 rows");
  expect(
    starter("Today").tiles.map((t) => [t.kind, heightOf(t), t.wide]),
  ).toEqual([
    ["attention", 1, false],
    ["schedule", 2, false],
    ["chats", 1, false],
    ["actions", 1, true],
  ]);
});

it("snaps drags and arrow keys to half or full width and one to three rows", () => {
  expect(snapWide(500, 900)).toBe(false);
  expect(snapWide(700, 900)).toBe(true);
  // A one-row section 288px tall on a grid with 16px gaps.
  expect(snapHeight(288, 300, 1, 16)).toBe(2);
  expect(snapHeight(288, 1000, 1, 16)).toBe(3);
  expect(snapHeight(592, -400, 2, 16)).toBe(1);
  const item = tile("chats");
  expect(keySize("ArrowRight", item)).toEqual({ wide: true });
  expect(keySize("ArrowDown", { ...item, rows: 10 })).toEqual({ rows: 10 });
  expect(keySize("ArrowUp", { ...item, rows: 5 })).toEqual({ rows: 3 });
  expect(keySize("Enter", item)).toBeNull();
});

it("accepts the section settings it knows and refuses others", () => {
  const data = defaults();
  data.views[0].tiles.push({ ...tile("writing"), goal: 500 });
  data.views[0].tiles.push({ ...tile("reading"), zotero: "ABCD1234" });
  localStorage.setItem(key, JSON.stringify(data));
  expect(readLayout(key).views[0].tiles.slice(-2)).toMatchObject([
    { kind: "writing", goal: 500 },
    { kind: "reading", zotero: "ABCD1234" },
  ]);
  data.views[0].tiles.push({ ...tile("writing"), goal: -5 });
  localStorage.setItem(key, JSON.stringify(data));
  expect(() => readLayout(key)).toThrow();
});
