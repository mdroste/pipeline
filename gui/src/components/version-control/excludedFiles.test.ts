import { expect, it } from "vitest";
import type { ChangedFile } from "../../lib/versionControlClient";
import { checkedAll, uncheckedAll } from "./excludedFiles";

const file = (path: string, isDirectory = false): ChangedFile => ({
  path,
  oldPath: null,
  status: "untracked",
  staged: false,
  unstaged: true,
  isDirectory,
  isSubmodule: false,
  nestedRepository: false,
  conflict: null,
});

it("include all keeps a file left out while it is off the list", () => {
  const listed = [file("paper.tex"), file("data", true), file("out/t.tex")];
  const excluded = new Set([
    "paper.tex",
    "data/raw.csv",
    "out",
    "secrets.local.json",
  ]);
  expect([...checkedAll(listed, excluded)]).toEqual(["secrets.local.json"]);
});

it("uncheck all adds the listed rows and keeps the rest", () => {
  const excluded = new Set(["secrets.local.json"]);
  expect([...uncheckedAll([file("paper.tex")], excluded)].sort()).toEqual([
    "paper.tex",
    "secrets.local.json",
  ]);
});
