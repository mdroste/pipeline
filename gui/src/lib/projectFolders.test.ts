import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  folderClient,
  folderRoots,
  inProject,
  pathIn,
  projectOf,
  splitFolderPath,
  type ProjectFolder,
} from "./projectFolders";
import { reviewsForProject } from "./project-overview/projectPaths";
import type { RunSummary } from "./reviewTypes";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

const folder = (
  id: string,
  name: string,
  root: string | null,
  main = false,
): ProjectFolder => ({
  id,
  name,
  main,
  root,
  missingRootAt: null,
  revision: 1,
  editsToReview: 0,
});
const folders = [
  folder("p", "paper", "/work/paper", true),
  folder("c", "Code", "/work/code"),
  folder("d", "Raw data", null),
];

describe("project folders", () => {
  beforeEach(() => invoke.mockReset());

  it("writes and reads a path in another folder", () => {
    expect(pathIn(folders[1], "do/main.do")).toBe("@Code/do/main.do");
    expect(pathIn(folders[0], "main.tex")).toBe("main.tex");
    expect(pathIn(null, "main.tex")).toBe("main.tex");
    const split = (path: string) => {
      const { folder, path: inside } = splitFolderPath(path, folders);
      return [folder?.id ?? null, inside];
    };
    expect(split("@code/do/main.do")).toEqual(["c", "do/main.do"]);
    expect(split("@Raw data/cps.dta")).toEqual(["d", "cps.dta"]);
    expect(split("@types/index.d.ts")).toEqual([null, "@types/index.d.ts"]);
    expect(split("@paper/main.tex")).toEqual([null, "@paper/main.tex"]);
    expect(split("main.tex")).toEqual([null, "main.tex"]);
  });

  it("names a location sent from inside a further folder as the project does", () => {
    expect(inProject("c", { path: "main.do", line: 4 }, folders)).toEqual({
      path: "@Code/main.do",
      line: 4,
    });
    expect(inProject("p", { path: "main.tex" }, folders)).toEqual({
      path: "main.tex",
    });
  });

  it("knows the project of each folder it has listed", async () => {
    invoke.mockResolvedValue(folders);
    expect(projectOf("c")).toBe("c");
    await folderClient.list("p");
    expect([projectOf("c"), projectOf("p"), projectOf("other")]).toEqual([
      "p",
      "p",
      "other",
    ]);
  });

  it("falls back to the one folder when the list can't be read", async () => {
    invoke.mockResolvedValueOnce(folders);
    expect(await folderRoots("p", "/work/paper")).toEqual([
      "/work/paper",
      "/work/code",
    ]);
    invoke.mockRejectedValueOnce(new Error("busy"));
    expect(await folderRoots("p", "/work/paper")).toEqual(["/work/paper"]);
    invoke.mockResolvedValueOnce(undefined);
    expect(await folderRoots("p", null)).toEqual([]);
  });

  it("finds the reviews of files in any folder", () => {
    const runs = ["/work/paper/main.tex", "/work/code/a.do", "/else/b.pdf"].map(
      (input_path, at) => ({ run_id: `r${at}`, input_path }) as RunSummary,
    );
    const ids = (roots: string | null | string[]) =>
      reviewsForProject(runs, roots, []).map((run) => run.run_id);
    expect(ids(["/work/paper", "/work/code"])).toEqual(["r0", "r1"]);
    expect(ids("/work/paper")).toEqual(["r0"]);
    expect(ids(null)).toEqual([]);
  });
});
