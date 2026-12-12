import { expect, it } from "vitest";
import { scanOutputs } from "./projectRoots";
import type {
  FileAdapter,
  FileListEntry,
  FilePreview,
} from "./fileWorkspaceClient";

function folder(
  files: Record<string, string>,
): Pick<FileAdapter, "list" | "read"> {
  return {
    async list(directory) {
      const entries = new Map<string, FileListEntry>();
      const prefix = directory ? directory + "/" : "";
      for (const path of Object.keys(files)) {
        if (!path.startsWith(prefix)) continue;
        const [name, ...tail] = path.slice(prefix.length).split("/");
        entries.set(name, {
          name,
          path: prefix + name,
          kind: tail.length ? "folder" : "file",
          size: 100,
          ignored: false,
          modifiedMs: 1,
          executable: false,
        });
      }
      return { directory, entries: [...entries.values()], truncated: false };
    },
    async read(path) {
      if (path.endsWith(".pdf") || path.endsWith(".pptx"))
        throw new Error("Unexpected binary read");
      return { text: files[path] } as FilePreview;
    },
  };
}

it("reviews a mature economics folder without merging different talks", async () => {
  const files: Record<string, string> = {
    "manuscript/main.tex":
      "\\documentclass{article}\n\\title{Local labor markets}",
    "manuscript/build/main.pdf": "",
    "manuscript/results.tex": "% \\documentclass{article}\nIncluded chapter",
    "manuscript/figures/map.pdf": "",
    "literature/cited paper.pdf": "",
    "archive/old talk.pptx": "",
    "unsorted/handout.pdf": "",
    "seminar.qmd":
      "---\ntitle: Faculty workshop\nformat:\n  revealjs:\n    theme: simple\noutput-file: faculty.pdf\n---\n",
    "faculty.pdf": "",
  };
  for (let n = 1; n <= 20; n++) {
    files["talks/" + n + "/main.tex"] =
      "\\documentclass[10pt]{beamer}\n\\title{Local labor markets}";
    files["talks/" + n + "/main.pdf"] = "";
  }
  const scan = await scanOutputs(folder(files), "/research", []);
  expect(scan.partial).toBe(false);
  expect(scan.rows.filter((r) => r.suggested)).toHaveLength(22);
  const talks = scan.rows.filter((r) => r.path.startsWith("talks/"));
  expect(new Set(talks.map((r) => r.title)).size).toBe(20);
  expect(
    talks.every(
      (r) => r.type === "slides" && r.pdf === r.path.replace(/tex$/, "pdf"),
    ),
  ).toBe(true);
  expect(scan.rows.find((r) => r.type === "paper" && r.suggested)?.pdf).toBe(
    "manuscript/build/main.pdf",
  );
  expect(scan.rows.find((r) => r.path === "seminar.qmd")).toMatchObject({
    pdf: "faculty.pdf",
    type: "slides",
  });
  expect(
    scan.rows
      .filter((r) => !r.suggested)
      .map((r) => r.path)
      .sort(),
  ).toEqual(["archive/old talk.pptx", "unsorted/handout.pdf"]);
});
it("leaves competing sources unpaired and recognizes prior captures", async () => {
  const files = {
    "main.tex": "\\documentclass{article}",
    "main.qmd": "---\ntitle: Draft\n---\n",
    "main.pdf": "",
    "talk.tex": "\\documentclass{beamer}",
    "talk.pdf": "",
  };
  const scan = await scanOutputs(
    folder(files),
    "/project",
    ["talk.pdf"],
    undefined,
    {
      "talk.pdf": {
        revision: "saved",
        title: "Existing talk",
        documentType: "slides",
      },
    },
  );
  expect(scan.rows.find((r) => r.path === "main.pdf")).toMatchObject({
    suggested: false,
  });
  expect(scan.rows.filter((r) => r.pdf)).toHaveLength(1);
  expect(scan.rows.find((r) => r.path === "talk.tex")).toMatchObject({
    existingRevision: "saved",
    known: false,
    title: "Existing talk",
  });
  const again = await scanOutputs(folder(files), "/project", [
    "talk.tex",
    "talk.pdf",
  ]);
  expect(again.rows.find((r) => r.path === "talk.tex")?.known).toBe(true);
});
