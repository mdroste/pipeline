import { describe, expect, it } from "vitest";
import {
  editDecision,
  editName,
  editPieces,
  editPlace,
  type EditVerdict,
} from "./editPresentation";
import type { DocumentEdit } from "./reviewTypes";

const edit = (fields: Partial<DocumentEdit> = {}): DocumentEdit => ({
  id: "a",
  location: "Section 1, p. 5, first paragraph",
  original: "The estimates are large.",
  replacement: "The estimates are small.",
  reason: "",
  check: "",
  ...fields,
});

const side = (pieces: ReturnType<typeof editPieces>, without: "add" | "del") =>
  pieces!
    .filter((piece) => piece.type !== without)
    .map((piece) => piece.text)
    .join("")
    .replace(/\s+/g, " ")
    .trim();

describe("editPieces", () => {
  it("marks a small change in place and loses no words of either version", () => {
    const original =
      "The figure reports dynamic estimates for partnerships around the reform and the repeal in each state.";
    const replacement =
      "The figure plots dynamic estimates for partnerships around the reform and the repeal in every state.";
    const pieces = editPieces(edit({ original, replacement }));
    expect(pieces?.filter((piece) => piece.type === "del")).toEqual([
      { type: "del", text: "reports " },
      { type: "del", text: "each " },
    ]);
    expect(side(pieces, "add")).toBe(original);
    expect(side(pieces, "del")).toBe(replacement);
  });

  it("joins changes that only a word separates", () => {
    const pieces = editPieces(
      edit({
        original: "We find that the split is small.",
        replacement: "We estimate that their share is small.",
      }),
    );
    expect(pieces?.map((piece) => [piece.type, piece.text.trim()])).toEqual([
      ["same", "We"],
      ["del", "find that the split"],
      ["add", "estimate that their share"],
      ["same", "is small."],
    ]);
  });

  it("shows both versions when a long passage was rewritten", () => {
    const words = (stem: string) =>
      Array.from({ length: 30 }, (_, index) => `${stem}${index}`).join(" ");
    expect(
      editPieces(edit({ original: words("a"), replacement: words("b") })),
    ).toBeNull();
  });

  it("strikes the whole passage for a deletion", () => {
    expect(editPieces(edit({ replacement: undefined }))).toEqual([
      { type: "del", text: "The estimates are large." },
    ]);
  });

  it("never splits a formula", () => {
    const pieces = editPieces(
      edit({
        original: "Then $ a + b $ rises.",
        replacement: "Then $ a + c $ rises.",
      }),
    );
    expect(pieces).toContainEqual({ type: "del", text: "$ a + b $ " });
    expect(pieces).toContainEqual({ type: "add", text: "$ a + c $ " });
  });
});

describe("edit names", () => {
  it("falls back to the place when an edit has no title", () => {
    expect(editPlace({ page: 5, section: "Section 1" })).toBe(
      "p. 5 · Section 1",
    );
    expect(editName(edit({ page: 5, section: "Section 1" }))).toBe(
      "p. 5 · Section 1",
    );
    expect(editName(edit({ title: "Repeats a claim" }))).toBe(
      "Repeats a claim",
    );
    expect(editName(edit())).toBe("Section 1, p. 5, first paragraph");
  });
});

describe("editDecision", () => {
  const edits = [
    edit({ id: "a", requires: ["b"] }),
    edit({ id: "b", requires: ["c"] }),
    edit({ id: "c" }),
    edit({ id: "d" }),
  ];
  const decide = (
    saved: Record<string, EditVerdict>,
    id: string,
    verdict: EditVerdict,
  ) =>
    Object.fromEntries(
      editDecision(edits, (key) => saved[key] ?? "", id, verdict),
    );

  it("accepts the edits an accepted edit needs", () => {
    expect(decide({}, "a", "accept")).toEqual({
      a: "accept",
      b: "accept",
      c: "accept",
    });
    expect(decide({}, "d", "accept")).toEqual({ d: "accept" });
  });

  it("takes back accepted edits that needed a skipped one", () => {
    const saved = { a: "accept", b: "accept", c: "accept" } as const;
    expect(decide(saved, "c", "reject")).toEqual({
      c: "reject",
      b: "reject",
      a: "reject",
    });
    // An undecided edit stays undecided.
    expect(decide({ c: "accept" }, "c", "")).toEqual({ c: "" });
  });
});
