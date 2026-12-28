import { expect, it } from "vitest";
import { filledReview } from "./reviewDraft";

const models = { agents: ["codex"], model_overrides: {}, effort_overrides: {} };
const seed = JSON.stringify(models);
const empty = {
  inputSelection: null,
  attachments: [],
  authorNote: "",
  setupInputs: {},
  matchWriting: true,
  parallelOverrides: { ...models },
  parallelOverridesSeed: seed,
  optionsOpen: false,
};

it("does not count the defaults New review fills in by itself", () => {
  expect(filledReview(empty)).toBeNull();
  expect(
    filledReview({
      ...empty,
      authorNote: "  ",
      setupInputs: { data: " " },
      matchWriting: false,
      parallelOverrides: { ...models, extraction_method: "local" },
    }),
  ).toBeNull();
  expect(
    filledReview({
      ...empty,
      parallelOverrides: null,
      parallelOverridesSeed: null,
    }),
  ).toBeNull();
});

it.each([
  [
    "a document",
    {
      inputSelection: {
        paths: ["/a.pdf"],
        interpretation: "document" as const,
        selectionKind: "file" as const,
      },
    },
  ],
  ["instructions", { authorNote: "Check the instruments." }],
  ["optional documents", { attachments: ["/appendix.pdf", "/code"] }],
  ["another file", { setupInputs: { data: "/data" } }],
  ["other models", { parallelOverrides: { ...models, agents: ["claude"] } }],
  ["open run options", { optionsOpen: true }],
])("counts %s", (_name, change) => {
  expect(filledReview({ ...empty, ...change })).not.toBeNull();
});

it("tells a started review from one whose run options were opened again", () => {
  const started = { ...empty, authorNote: "Check the instruments." };
  expect(filledReview({ ...started, optionsOpen: true })).not.toBe(
    filledReview(started),
  );
});
