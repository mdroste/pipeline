import { expect, it } from "vitest";
import { exportFileName } from "./exportFileName";

it("keeps titles written in other scripts", () => {
  expect(exportFileName("Обзор литературы", "conversation")).toBe(
    "Обзор литературы",
  );
  expect(exportFileName("研究ノート", "conversation")).toBe("研究ノート");
});

it("replaces only characters file systems reject", () => {
  expect(exportFileName('Draft: "A/B" test?', "conversation")).toBe(
    "Draft- -A-B- test-",
  );
  expect(exportFileName("C:\\temp|notes", "conversation")).toBe("C-temp-notes");
  expect(exportFileName("  Notes\tfor\nmonday.  ", "conversation")).toBe(
    "Notes for monday",
  );
});

it("falls back when no letters or digits remain", () => {
  expect(exportFileName("???", "conversation")).toBe("conversation");
  expect(exportFileName("", "conversation")).toBe("conversation");
  expect(exportFileName("CON", "conversation")).toBe("conversation");
});

it("bounds long titles", () => {
  expect(exportFileName("a".repeat(300), "conversation")).toHaveLength(120);
});
