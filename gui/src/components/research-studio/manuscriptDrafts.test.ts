import { afterEach, expect, it, vi } from "vitest";
import {
  fileDraftKey,
  listFileDraftPaths,
  projectFileScope,
  writeFileDraft,
} from "../../lib/sharedFileDrafts";
import {
  draftsLeftOutOfBuild,
  leftOutOfBuildNote,
  saveRetainedManuscriptDrafts,
} from "./manuscriptDrafts";

const mocks = vi.hoisted(() => ({ mutate: vi.fn() }));
vi.mock("../../lib/studioClient", () => ({
  studioClient: { mutate: mocks.mutate },
}));

const scope = projectFileScope("ws", "");
const keep = (...paths: string[]) => {
  for (const path of paths)
    writeFileDraft(scope, {
      file: { path, hash: `hash of ${path}`, text: "Saved" },
      draft: `Draft of ${path}`,
    });
};
const saved = () => mocks.mutate.mock.calls.map(([, action]) => action.path);

afterEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
});

it("reports a corrupt retained draft as unreadable before saving anything", async () => {
  localStorage.setItem(fileDraftKey(scope, "chapter.tex"), "{not json");
  await expect(
    saveRetainedManuscriptDrafts("ws", "", "main.tex"),
  ).rejects.toThrow(
    "Couldn’t read a saved draft. Open that file before building.",
  );
  expect(mocks.mutate).not.toHaveBeenCalled();
});

it("saves the kept drafts of a Typst manuscript's other files", async () => {
  keep("chapters/intro.typ");
  mocks.mutate.mockResolvedValue({ hash: "saved" });
  await saveRetainedManuscriptDrafts("ws", "", "main.typ");
  expect(mocks.mutate.mock.calls).toEqual([
    [
      "ws",
      {
        action: "saveText",
        checkpointId: null,
        path: "chapters/intro.typ",
        expectedHash: "hash of chapters/intro.typ",
        content: "Draft of chapters/intro.typ",
      },
    ],
  ]);
  expect(listFileDraftPaths(scope)).toEqual([]);
});

it("saves what the engine reads, and names the scripts it leaves unsaved", async () => {
  mocks.mutate.mockResolvedValue({ hash: "saved" });
  keep("model.R", "notes.md", "refs.bib", "results.qmd");
  await saveRetainedManuscriptDrafts("ws", "", "main.tex", "latexmk");
  expect(saved()).toEqual(["refs.bib"]);
  // A TeX build reads none of the others, so they are no concern of its sheet.
  expect(draftsLeftOutOfBuild("ws", "", "latexmk")).toEqual([]);

  mocks.mutate.mockClear();
  await saveRetainedManuscriptDrafts("ws", "", "main.qmd", "quarto");
  expect(saved().sort()).toEqual(["notes.md", "results.qmd"]);
  expect(draftsLeftOutOfBuild("ws", "", "quarto")).toEqual(["model.R"]);
  expect(listFileDraftPaths(scope)).toEqual(["model.R"]);
});

it("says which files the build leaves out", () => {
  expect(leftOutOfBuildNote(["a.R"])).toBe(
    "a.R has unsaved changes. The build uses the file as last saved.",
  );
  expect(leftOutOfBuildNote(["a.R", "b.R"])).toMatch(/^a\.R and b\.R have /);
  expect(leftOutOfBuildNote(["a.R", "b.R", "c.R", "d.R", "e.R"])).toMatch(
    /^a\.R, b\.R, c\.R and 2 more have /,
  );
});

it.each(["shared", "earlier"])(
  "says how to settle the %s draft of a file that is gone, and keeps it",
  async (kind) => {
    const earlier = "pipeline.manuscriptDraft.ws.working.paper.tex";
    if (kind === "shared") keep("paper.tex");
    else
      localStorage.setItem(
        earlier,
        JSON.stringify({
          file: {
            path: "paper.tex",
            hash: "h",
            content: "",
            checkpointId: null,
          },
          draft: "Mine",
        }),
      );
    mocks.mutate.mockRejectedValue({
      code: "file_missing",
      message: "Missing file: paper.tex",
    });
    await expect(
      saveRetainedManuscriptDrafts("ws", "", "main.tex"),
    ).rejects.toThrow(
      "paper.tex was moved or deleted, and it still has an unsaved draft. Choose it in the file menu",
    );
    if (kind === "shared")
      expect(listFileDraftPaths(scope)).toEqual(["paper.tex"]);
    else expect(localStorage.getItem(earlier)).toContain("Mine");
  },
);

it("builds past a damaged earlier draft, which stays in storage", async () => {
  const key = "pipeline.manuscriptDraft.ws.working.old.tex";
  localStorage.setItem(key, "{not json");
  keep("chapter.tex");
  mocks.mutate.mockResolvedValue({ hash: "saved" });
  await saveRetainedManuscriptDrafts("ws", "", "main.tex");
  expect(saved()).toEqual(["chapter.tex"]);
  expect(localStorage.getItem(key)).toBe("{not json");
});
