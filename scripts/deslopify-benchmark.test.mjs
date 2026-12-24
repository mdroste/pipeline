import assert from "node:assert/strict";
import { test } from "node:test";
import { promptFor, score, testPassages } from "./deslopify-benchmark.mjs";

const paragraph = (text, origin, source = "A") => ({ text, origin, source });
const rows = (...scores) => ({
  paragraphs: scores.map((value, index) => ({
    paragraph: `P${index + 1}`,
    score: value,
  })),
});

test("a document reaches the reader as the app sends it", () => {
  const prompt = promptFor({
    paragraphs: [paragraph("Costs $& more.", "human"), paragraph("Two.", "ai")],
  });
  assert.match(
    prompt,
    /^THE PARAGRAPHS\n\n\[P1\] Costs \$& more\.\n\n\[P2\] Two\.\n\nEND/,
  );
  assert.ok(!prompt.includes("{item}"));
});

test("the reader test is half human and half AI", () => {
  const { paragraphs } = testPassages();
  const ai = paragraphs.filter(({ origin }) => origin === "ai");
  assert.equal(ai.length * 2, paragraphs.length);
});

test("each paragraph counts once, at the line, and all have to be answered", () => {
  const documents = [
    {
      name: "one",
      paragraphs: [
        paragraph("a", "human"),
        paragraph("b", "ai"),
        paragraph("c", "copyedited"),
      ],
    },
    { name: "two", paragraphs: [paragraph("a", "human")] },
  ];
  const result = score(
    documents,
    new Map([
      ["one", rows(10, 35, 34)],
      ["two", rows(90)],
    ]),
    35,
  );
  assert.deepEqual(
    Object.values(result.kinds).map(({ flagged, total }) => [flagged, total]),
    [
      [0, 1],
      [1, 1],
      [0, 1],
    ],
  );
  assert.ok(result.passed);
  // An answer given twice is no answer, as in the app.
  const twice = rows(10, 90, 5);
  twice.paragraphs.push({ paragraph: "P2", score: 90 });
  const missing = score(documents.slice(0, 1), new Map([["one", twice]]), 35);
  assert.equal(missing.unanswered, 1);
  assert.ok(!missing.passed);
});

test("two false alarms in one paper fail a reader", () => {
  const human = Array.from({ length: 200 }, (_, index) =>
    paragraph(`h${index}`, "human", index < 100 ? "A" : "B"),
  );
  const documents = [
    { name: "d", paragraphs: [...human, paragraph("x", "ai")] },
  ];
  const answer = (...wrong) =>
    new Map([
      [
        "d",
        rows(...human.map((_, index) => (wrong.includes(index) ? 80 : 3)), 95),
      ],
    ]);
  assert.ok(score(documents, answer(5, 150), 35).passed);
  assert.ok(!score(documents, answer(5, 6), 35).passed);
});
