import { describe, expect, it } from "vitest";
import type { PrimaryInputSelection } from "../../lib/workflowTypes";
import { carriedOptions, sameLaunchTarget } from "./reviewLaunchPlan";

describe("sameLaunchTarget", () => {
  const selection: PrimaryInputSelection = {
    paths: ["/draft.pdf"],
    interpretation: "document",
    selectionKind: "file",
  };
  const target = {
    profileId: "review",
    profileConfigSnapshotId: "config-1",
    paperPath: "/draft.pdf",
    inputSelection: selection,
  };

  it("matches a copy of the same choices", () => {
    expect(
      sameLaunchTarget(target, {
        ...target,
        inputSelection: { ...selection, paths: ["/draft.pdf"] },
      }),
    ).toBe(true);
  });

  it.each([
    { profileId: "other" },
    { profileConfigSnapshotId: "config-2" },
    { paperPath: "/other.pdf" },
    { inputSelection: null },
    { inputSelection: { ...selection, reviewHandoffId: "handoff" } },
  ])("tells %o apart", (change) => {
    expect(sameLaunchTarget(target, { ...target, ...change })).toBe(false);
  });
});

describe("carriedOptions", () => {
  type Declared = Parameters<typeof carriedOptions>[1];
  const declared = (
    variables: Record<string, unknown>[],
    inputSlots: Record<string, unknown>[] = [],
  ) => ({ variables, inputSlots }) as unknown as Declared;

  it("keeps the values whose option is still the same kind", () => {
    const old = declared([
      { key: "journal" },
      { key: "tone", kind: "choice", choices: ["plain", "formal"] },
      { key: "field", kind: "choice", choices: ["labor", "trade"] },
      { key: "length" },
    ]);
    const latest = declared([
      { key: "journal", kind: "text" },
      { key: "tone", kind: "choice", choices: ["plain"] },
      { key: "field", kind: "choice", choices: ["trade"] },
      { key: "length", kind: "choice", choices: ["10"] },
      { key: "added" },
    ]);
    const values = {
      journal: "AER",
      tone: "plain",
      field: "labor",
      length: "10",
      gone: "x",
    };
    expect(carriedOptions({ values, inputs: {} }, old, latest)).toEqual({
      values: { journal: "AER", tone: "plain" },
      inputs: {},
    });
  });

  it("never carries a secret, before or after the change", () => {
    const old = declared(
      [{ key: "was", secret: true }, { key: "becomes" }],
      [
        { key: "sealed", sensitivity: "secret" },
        { key: "data", sensitivity: "normal" },
        { key: "folder", mode: "folder", sensitivity: "normal" },
      ],
    );
    const latest = declared(
      [{ key: "was" }, { key: "becomes", secret: true }],
      [
        { key: "sealed", sensitivity: "secret" },
        { key: "data", mode: "document", sensitivity: "normal" },
        { key: "folder", sensitivity: "normal" },
      ],
    );
    expect(
      carriedOptions(
        {
          values: { was: "token", becomes: "text" },
          inputs: { sealed: "/a", data: "/b", folder: "/c" },
        },
        old,
        latest,
      ),
    ).toEqual({ values: {}, inputs: { data: "/b" } });
  });
});
