import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, it } from "vitest";
import { HABIT_NAMES, habitMeaning, kindMeaning } from "./habits";

const prompt = (name: string) =>
  readFileSync(join(process.cwd(), "src-tauri/prompts/declaude", name), "utf8");

it("has a meaning for every habit the review names", () => {
  const { habits } = JSON.parse(prompt("habits.json")) as {
    habits: { name: string }[];
  };
  expect([...HABIT_NAMES].sort()).toEqual(
    [...habits.map((habit) => habit.name), "Chat leftover"].sort(),
  );
  expect(habitMeaning("Said already")).toMatch(/^Repeats/);
  // A pattern from an earlier workflow has none.
  expect(habitMeaning("Stranded caveat")).toBeUndefined();
  expect(habitMeaning(undefined)).toBeUndefined();
});

it("has a meaning for every kind of wording the writer is asked for", () => {
  const rewrite = prompt("rewrite.md");
  for (const kind of ["trim", "say it", "join", "finish it"]) {
    expect(rewrite).toContain(kind);
    expect(kindMeaning(kind)).toBeTruthy();
  }
  expect(kindMeaning("cut")).toBeUndefined();
});
