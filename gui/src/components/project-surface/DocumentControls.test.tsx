import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { useState } from "react";
import { beforeEach, expect, it, vi } from "vitest";
import * as discovery from "../../lib/projectRoots";
import DocumentControls from "./DocumentControls";
import { makeProjectHome } from "../../test/projectSurfaceFixtures";
import type { PaperWithRevision } from "../../lib/workbench/researchTypes";
const api = vi.hoisted(() => ({
  importPaper: vi.fn(),
  agentLocks: vi.fn(),
  setOutputLocks: vi.fn(),
  documentVersions: vi.fn(),
  updateDocument: vi.fn(),
  read: vi.fn(),
}));
vi.mock("../../lib/workbench/researchClient", () => ({ researchClient: api }));
vi.mock("../../lib/projectClient", () => ({ projectClient: api }));
const document = (
  id: string,
  title: string,
  kind: "paper" | "slides",
  archived = false,
): PaperWithRevision => ({
  paper: {
    id,
    workspaceId: "ws",
    title,
    role: kind === "paper" ? "manuscript" : "other",
    documentType: kind,
    archived,
    pinned: false,
    revision: 1,
    currentRevisionId: `${id}-2`,
    updatedAt: "2026-11-16T12:00:00Z",
    createdAt: "2026-11-01T12:00:00Z",
  },
  revision: {
    id: `${id}-2`,
    paperId: id,
    capturedAt: "2026-11-16T12:00:00Z",
  } as PaperWithRevision["revision"],
});
const docs = [
  document("paper", "Main paper", "paper"),
  document("seminar", "Seminar deck", "slides"),
  document("conference", "Conference deck", "slides"),
  document("old", "Last year's talk", "slides", true),
];
const error = vi.fn();
function Harness() {
  const [revisionId, onSelect] = useState<string | null>("seminar-2");
  return (
    <>
      <output>{revisionId}</output>
      <DocumentControls
        data={{ ...makeProjectHome(), papers: docs }}
        workspaceId="ws"
        revisionId={revisionId}
        onSelect={onSelect}
        run={async (work) => {
          await work();
        }}
        reportError={error}
        onImport={vi.fn()}
      />
    </>
  );
}
beforeEach(() => {
  vi.clearAllMocks();
  api.documentVersions.mockImplementation(async (_ws, id) => [
    { id: `${id}-2`, paperId: id, capturedAt: "2026-11-16T12:00:00Z" },
    { id: `${id}-1`, paperId: id, capturedAt: "2026-11-01T12:00:00Z" },
  ]);
  api.read.mockImplementation(async (_ws, id: string) => ({
    revision: { id, paperId: id.split("-")[0] },
  }));
  api.updateDocument.mockResolvedValue(docs[1]);
});
function ListHarness() {
  const [revisionId, onSelect] = useState<string | null>(null);
  return (
    <>
      <output>{revisionId}</output>
      <DocumentControls
        data={{ ...makeProjectHome(), papers: docs }}
        workspaceId="ws"
        revisionId={revisionId}
        onSelect={onSelect}
        listing={!revisionId}
        run={async (work) => {
          await work();
        }}
        reportError={error}
        onImport={vi.fn()}
      />
    </>
  );
}
it("lists the documents on the page, filters them and opens the chosen one", async () => {
  render(<ListHarness />);
  const table = screen.getByRole("table", { name: "Documents" });
  expect(within(table).getAllByRole("row")).toHaveLength(4);
  expect(within(table).queryByText("Last year's talk")).toBeNull();
  expect(await within(table).findAllByRole("cell", { name: "2" })).toHaveLength(
    3,
  );
  fireEvent.click(
    screen.getByRole("combobox", { name: "Filter document type" }),
  );
  fireEvent.click(screen.getByRole("option", { name: "Slides" }));
  expect(
    within(table).queryByRole("button", { name: "Main paper" }),
  ).toBeNull();
  expect(within(table).getAllByRole("row")).toHaveLength(3);
  fireEvent.change(
    screen.getByRole("searchbox", { name: "Search documents" }),
    {
      target: { value: "conference" },
    },
  );
  fireEvent.click(
    within(table).getByRole("button", { name: "Conference deck" }),
  );
  expect(screen.getByRole("status")).toHaveTextContent("conference-2");
  expect(screen.queryByRole("table")).toBeNull();
  await waitFor(() =>
    expect(api.documentVersions).toHaveBeenLastCalledWith("ws", "conference"),
  );
});
it("shows the same actions from the row menu and keyboard without opening the document", async () => {
  render(<ListHarness />);
  const action = screen.getByRole("button", { name: "Actions for Main paper" });
  fireEvent.click(action);
  const menu = screen.getByRole("menu", { name: "Actions for Main paper" });
  expect(within(menu).getByRole("menuitem", { name: "Read" })).toBeVisible();
  fireEvent.keyDown(menu, { key: "Escape" });
  const title = screen.getByRole("button", { name: "Main paper" });
  fireEvent.keyDown(title, { key: "F10", shiftKey: true });
  expect(
    screen.getByRole("menuitem", { name: "Archive document" }),
  ).toBeVisible();
  expect(screen.getByRole("table")).toBeVisible();
});
it("clears a search without changing the archived scope", () => {
  render(<ListHarness />);
  fireEvent.click(screen.getByRole("radio", { name: "Archived" }));
  fireEvent.change(screen.getByRole("searchbox"), {
    target: { value: "no such title" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Clear filters" }));
  expect(
    screen.getByRole("button", { name: "Last year's talk" }),
  ).toBeVisible();
});
it("offers Clear filters when nothing matches", () => {
  render(<ListHarness />);
  fireEvent.change(
    screen.getByRole("searchbox", { name: "Search documents" }),
    {
      target: { value: "nothing like this" },
    },
  );
  expect(screen.getByText("No matches.")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Clear filters" }));
  expect(
    within(screen.getByRole("table", { name: "Documents" })).getAllByRole(
      "row",
    ),
  ).toHaveLength(4);
});
it("switches documents from the reader without listing archived ones", () => {
  render(<Harness />);
  fireEvent.click(
    screen.getByRole("button", { name: "Choose document and version" }),
  );
  const browser = screen.getByRole("region", { name: "Document browser" });
  expect(within(browser).queryByText("Last year's talk")).toBeNull();
  fireEvent.click(within(browser).getByRole("button", { name: /Main paper/ }));
  expect(screen.getByRole("status")).toHaveTextContent("paper-2");
});
it("keeps document identity while reading an old version and selecting it as current", async () => {
  render(<Harness />);
  fireEvent.click(
    screen.getByRole("button", { name: "Choose document and version" }),
  );
  const version = await screen.findByRole("combobox", {
    name: "Version of Seminar deck",
  });
  await waitFor(() => expect(version).toHaveTextContent("Version 2"));
  fireEvent.click(version);
  fireEvent.click(
    screen.getByRole("option", { name: /Version 1 · Earlier · Nov 1, 2026/ }),
  );
  expect(
    screen.getByRole("button", { name: "Choose document and version" }),
  ).toHaveTextContent("Seminar deck");
  fireEvent.click(screen.getByRole("button", { name: "More" }));
  fireEvent.click(
    screen.getByRole("menuitem", { name: "Make current version" }),
  );
  await waitFor(() =>
    expect(api.updateDocument).toHaveBeenCalledWith(
      expect.objectContaining({
        paperId: "seminar",
        currentRevisionId: "seminar-1",
        expectedRevision: docs[1].paper.revision,
      }),
    ),
  );
  expect(api.updateDocument.mock.calls[0][0]).not.toHaveProperty("title");
  expect(api.updateDocument.mock.calls[0][0]).not.toHaveProperty(
    "documentType",
  );
  expect(api.updateDocument.mock.calls[0][0].paperId).not.toBe("paper");
});
it("edits title and document type without creating a new document or revision", async () => {
  render(<Harness />);
  fireEvent.click(screen.getByRole("button", { name: "More" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Document details…" }));
  fireEvent.change(screen.getByLabelText("Document name"), {
    target: { value: "Response to referees" },
  });
  fireEvent.click(screen.getByRole("combobox", { name: "Document type" }));
  fireEvent.click(screen.getByRole("option", { name: "Response letter" }));
  fireEvent.click(screen.getByRole("button", { name: "Save details" }));
  await waitFor(() =>
    expect(api.updateDocument).toHaveBeenCalledWith(
      expect.objectContaining({
        paperId: "seminar",
        title: "Response to referees",
        documentType: "response",
        expectedRevision: docs[1].paper.revision,
      }),
    ),
  );
});

it("captures a saved Office package against its current head and compares the two revisions", async () => {
  const doc = document("seminar", "Seminar", "slides");
  doc.revision = {
    ...doc.revision!,
    inputKind: "pptx",
    entrypoint: "C:\\work\\slides.pptx",
  };
  const updated = { ...doc, revision: { ...doc.revision, id: "new-capture" } };
  api.importPaper.mockResolvedValue(updated);
  const select = vi.fn(),
    pin = vi.fn();
  render(
    <DocumentControls
      workspaceId="ws"
      root={"C:\\work"}
      data={{ ...makeProjectHome(), papers: [doc] }}
      revisionId={doc.revision.id}
      onSelect={select}
      onCompareCaptured={pin}
      onImport={vi.fn()}
      reportError={error}
      run={async (work) => {
        await work();
      }}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "More" }));
  fireEvent.click(
    screen.getByRole("menuitem", { name: "Capture and compare saved version" }),
  );
  await waitFor(() => expect(select).toHaveBeenCalledWith("new-capture"));
  expect(pin).toHaveBeenCalledWith("seminar-2");
  expect(api.importPaper).toHaveBeenCalledWith(
    expect.objectContaining({
      workspaceId: "ws",
      paperId: "seminar",
      path: "C:\\work\\slides.pptx",
    }),
    "seminar-2",
  );
});

it("locks the working pair of an archived deck through its Documents menu", async () => {
  const talk = document("old", "AEA seminar", "slides", true);
  Object.assign(talk.revision!, {
    inputKind: "pdf",
    entrypoint: "/project/talks/AEA/build/main.pdf",
    dependencyManifest: { outputSource: "/project/talks/AEA/main.tex" },
  });
  api.agentLocks.mockResolvedValue([]);
  api.setOutputLocks.mockResolvedValue([
    "talks/AEA/main.tex",
    "talks/AEA/build/main.pdf",
  ]);
  render(
    <DocumentControls
      data={{ ...makeProjectHome(), papers: [talk] }}
      root="/project"
      workspaceId="ws"
      revisionId="old-2"
      onSelect={vi.fn()}
      run={async (f) => {
        await f();
      }}
      reportError={error}
      onImport={vi.fn()}
    />,
  );
  fireEvent.contextMenu(
    screen.getByRole("button", { name: "Choose document and version" }),
  );
  fireEvent.click(
    await screen.findByRole("menuitem", { name: "Assistant file locks…" }),
  );
  const dialog = within(
    await screen.findByRole("dialog", { name: "Assistant file locks" }),
  );
  fireEvent.click(
    await dialog.findByRole("button", { name: "Lock both files" }),
  );
  expect(api.setOutputLocks).toHaveBeenCalledWith(
    "ws",
    "/project",
    ["talks/AEA/main.tex", "talks/AEA/build/main.pdf"],
    true,
  );
  expect(
    await dialog.findByRole("button", { name: "Unlock both files" }),
  ).toBeEnabled();
});

it("finds a manually imported deck's PDF in its own talk folder", async () => {
  const talk = document("talk", "Seminar", "slides");
  Object.assign(talk.revision!, {
    inputKind: "tex",
    entrypoint: "/project/NBER/main.tex",
    dependencyManifest: {},
  });
  const scan = vi.spyOn(discovery, "discoverOutputs").mockResolvedValue({
    root: "/project",
    partial: false,
    rows: ["AEA", "NBER"].map((venue) => ({
      path: venue + "/main.tex",
      pdf: venue + "/build/main.pdf",
      title: "Seminar",
      type: "slides",
      suggested: true,
      known: true,
    })),
  });
  api.agentLocks.mockResolvedValue([]);
  try {
    render(
      <DocumentControls
        data={{ ...makeProjectHome(), papers: [talk] }}
        root="/project"
        workspaceId="ws"
        revisionId="talk-2"
        onSelect={vi.fn()}
        run={async (f) => {
          await f();
        }}
        reportError={error}
        onImport={vi.fn()}
      />,
    );
    fireEvent.contextMenu(
      screen.getByRole("button", { name: "Choose document and version" }),
    );
    fireEvent.click(
      await screen.findByRole("menuitem", { name: "Assistant file locks…" }),
    );
    const dialog = within(
      await screen.findByRole("dialog", { name: "Assistant file locks" }),
    );
    expect(await dialog.findByText("NBER/build/main.pdf")).toBeVisible();
    fireEvent.click(dialog.getByRole("button", { name: "Lock both files" }));
    expect(api.setOutputLocks).toHaveBeenCalledWith(
      "ws",
      "/project",
      ["NBER/main.tex", "NBER/build/main.pdf"],
      true,
    );
  } finally {
    scan.mockRestore();
  }
});

function openImportedOutputs(papers: PaperWithRevision[]) {
  const onSelect = vi.fn();
  const onImport = vi.fn();
  render(
    <DocumentControls
      data={{ ...makeProjectHome(), papers }}
      workspaceId="ws"
      root="/project"
      revisionId={papers[0].revision!.id}
      onSelect={onSelect}
      onImport={onImport}
      listing
      onToggleList={vi.fn()}
      reportError={error}
      run={async (work) => {
        await work();
      }}
    />,
  );
  return { onSelect, onImport };
}

function importedTalk(
  id: string,
  source: string,
  pdf: string,
  archived = false,
) {
  const talk = document(id, id, "slides", archived);
  Object.assign(talk.revision!, {
    inputKind: "pdf",
    entrypoint: "/project/" + pdf,
    dependencyManifest: { outputSource: "/project/" + source },
  });
  return talk;
}

it("locks the archived talks in a collection of 20 imported decks with one write", async () => {
  const talks = Array.from({ length: 20 }, (_, i) =>
    importedTalk(
      "Talk " + i,
      "venue" + i + "/main.tex",
      "venue" + i + "/build/main.pdf",
      i % 2 === 0,
    ),
  );
  api.agentLocks.mockResolvedValue(["venue0"]);
  api.setOutputLocks.mockResolvedValue([]);
  const scan = vi.spyOn(discovery, "discoverOutputs");
  try {
    const { onSelect, onImport } = openImportedOutputs(talks);
    fireEvent.click(
      screen.getByRole("combobox", { name: "Filter document type" }),
    );
    fireEvent.click(screen.getByRole("option", { name: "Slides" }));
    fireEvent.change(screen.getByLabelText("Search documents"), {
      target: { value: "Talk" },
    });
    fireEvent.click(screen.getByRole("radio", { name: "Archived" }));
    fireEvent.click(
      screen.getByRole("button", { name: "Document list actions" }),
    );
    fireEvent.click(
      screen.getByRole("menuitem", { name: "Lock multiple outputs…" }),
    );
    const dialog = within(
      screen.getByRole("dialog", { name: "Lock multiple outputs" }),
    );
    expect(dialog.getByLabelText("Archived only")).toBeChecked();
    expect(
      dialog.getByLabelText("Search outputs by title or path"),
    ).toHaveValue("Talk");
    expect(
      dialog.getByRole("combobox", { name: "Filter by output type" }),
    ).toHaveAttribute("data-value", "slides");
    const all = await dialog.findByLabelText("Select all matching outputs (9)");
    expect(
      dialog.getByLabelText("Lock Talk 0 · venue0/main.tex"),
    ).toBeDisabled();
    expect(dialog.queryByLabelText("Lock Talk 1 · venue1/main.tex")).toBeNull();
    fireEvent.click(all);
    fireEvent.click(dialog.getByRole("button", { name: "Lock 18 files" }));
    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: "Lock multiple outputs" }),
      ).toBeNull(),
    );
    expect(api.setOutputLocks).toHaveBeenCalledTimes(1);
    const expected = Array.from(
      { length: 9 },
      (_, i) => "venue" + (i + 1) * 2,
    ).flatMap((dir) => [dir + "/main.tex", dir + "/build/main.pdf"]);
    expect(api.setOutputLocks).toHaveBeenCalledWith(
      "ws",
      "/project",
      expect.arrayContaining(expected),
      true,
    );
    expect(api.setOutputLocks.mock.calls[0][2]).toHaveLength(expected.length);
    expect(scan).not.toHaveBeenCalled();
    expect(onImport).not.toHaveBeenCalled();
    expect(onSelect).not.toHaveBeenCalled();
  } finally {
    scan.mockRestore();
  }
});

it("keeps imported decks with a shared source independently selectable", async () => {
  api.agentLocks.mockResolvedValue([]);
  api.setOutputLocks.mockResolvedValue([]);
  openImportedOutputs(
    ["AEA", "NBER"].map((venue) =>
      importedTalk(venue, "main.tex", venue + "/main.pdf"),
    ),
  );
  fireEvent.click(
    screen.getByRole("button", { name: "Document list actions" }),
  );
  fireEvent.click(
    screen.getByRole("menuitem", { name: "Lock multiple outputs…" }),
  );
  const dialog = within(
    screen.getByRole("dialog", { name: "Lock multiple outputs" }),
  );
  const aea = dialog.getByLabelText("Lock AEA · main.tex");
  await waitFor(() => expect(aea).toBeEnabled());
  fireEvent.click(aea);
  expect(dialog.getByLabelText("Lock NBER · main.tex")).not.toBeChecked();
  fireEvent.click(dialog.getByRole("button", { name: "Lock 2 files" }));
  await waitFor(() =>
    expect(api.setOutputLocks).toHaveBeenCalledWith(
      "ws",
      "/project",
      ["main.tex", "AEA/main.pdf"],
      true,
    ),
  );
});

it("resolves source-only and PDF-only imports in one lookup while omitting unimported talks", async () => {
  const talks = ["AEA", "NBER"].map((venue, i) => {
    const talk = document(venue, venue + " seminar", "slides");
    Object.assign(talk.revision!, {
      inputKind: i ? "pdf" : "tex",
      entrypoint: "/project/" + venue + (i ? "/build/main.pdf" : "/main.tex"),
      dependencyManifest: {},
    });
    return talk;
  });
  const scan = vi.spyOn(discovery, "discoverOutputs").mockResolvedValue({
    root: "/project",
    partial: false,
    rows: ["AEA", "NBER", "Other"].map((venue) => ({
      path: venue + "/main.tex",
      pdf: venue + "/build/main.pdf",
      title: "Talk",
      type: "slides",
      suggested: true,
      known: true,
    })),
  });
  api.agentLocks.mockResolvedValue([]);
  api.setOutputLocks.mockResolvedValue([]);
  try {
    openImportedOutputs(talks);
    fireEvent.click(
      screen.getByRole("button", { name: "Document list actions" }),
    );
    fireEvent.click(
      screen.getByRole("menuitem", { name: "Lock multiple outputs…" }),
    );
    const dialog = within(
      screen.getByRole("dialog", { name: "Lock multiple outputs" }),
    );
    await dialog.findByText("Compiled PDF · AEA/build/main.pdf");
    expect(
      dialog.getByLabelText("Lock NBER seminar · NBER/main.tex"),
    ).toBeEnabled();
    expect(dialog.queryByText(/Other/)).toBeNull();
    fireEvent.click(dialog.getByLabelText("Select all matching outputs (2)"));
    fireEvent.click(dialog.getByRole("button", { name: "Lock 4 files" }));
    expect(api.setOutputLocks).toHaveBeenCalledWith(
      "ws",
      "/project",
      [
        "AEA/main.tex",
        "AEA/build/main.pdf",
        "NBER/main.tex",
        "NBER/build/main.pdf",
      ],
      true,
    );
    expect(scan).toHaveBeenCalledTimes(1);
  } finally {
    scan.mockRestore();
  }
});

it("lets the user retry a failed pair lookup before locking a manually imported PDF", async () => {
  const talk = document("seminar", "Seminar", "slides");
  Object.assign(talk.revision!, {
    inputKind: "pdf",
    entrypoint: "/project/seminar/slides.pdf",
    dependencyManifest: {},
  });
  const scan = vi
    .spyOn(discovery, "discoverOutputs")
    .mockRejectedValueOnce(new Error("Folder unavailable"))
    .mockResolvedValue({
      root: "/project",
      partial: false,
      rows: [
        {
          path: "seminar/slides.qmd",
          pdf: "seminar/slides.pdf",
          type: "slides",
          title: "Seminar",
          known: true,
          suggested: true,
        },
      ],
    });
  api.agentLocks.mockResolvedValue([]);
  api.setOutputLocks.mockResolvedValue([]);
  try {
    openImportedOutputs([talk]);
    fireEvent.click(
      screen.getByRole("button", { name: "Document list actions" }),
    );
    fireEvent.click(
      screen.getByRole("menuitem", { name: "Lock multiple outputs…" }),
    );
    const dialog = within(
      screen.getByRole("dialog", { name: "Lock multiple outputs" }),
    );
    await dialog.findByText("PDF only · seminar/slides.pdf");
    fireEvent.click(dialog.getByLabelText("Lock Seminar · seminar/slides.pdf"));
    expect(dialog.getByRole("button", { name: "Lock 1 file" })).toBeEnabled();
    fireEvent.click(dialog.getByRole("button", { name: "Retry" }));
    const lock = await dialog.findByRole("button", { name: "Lock 2 files" });
    expect(api.setOutputLocks).not.toHaveBeenCalled();
    fireEvent.click(lock);
    await waitFor(() =>
      expect(api.setOutputLocks).toHaveBeenCalledWith(
        "ws",
        "/project",
        ["seminar/slides.qmd", "seminar/slides.pdf"],
        true,
      ),
    );
  } finally {
    scan.mockRestore();
  }
});
