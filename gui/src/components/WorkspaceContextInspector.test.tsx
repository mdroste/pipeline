import { render, screen, within } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import WorkspaceContextInspector from "./WorkspaceContextInspector";
import WorkspaceInspectors from "./workspace/WorkspaceInspectors";
import type { ConversationProvider } from "../lib/workspaceProviders";

const mocks = vi.hoisted(() => ({
  effectiveHarness: vi.fn(),
  harnessCatalog: vi.fn(),
}));
vi.mock("../lib/workbench/harnessClient", () => ({ harnessClient: mocks }));

const harness = (fields: Record<string, unknown> = {}) => ({
  preset: { name: "Default", instructions: "" },
  enabledModules: ["paper_tools"],
  unavailableModules: [],
  webSearch: false,
  dynamicTools: [{ name: "project_files" }, { name: "project_read" }],
  moduleAvailability: [
    { id: "paper_tools", available: true, reasons: [] },
    { id: "own_writing", available: true, reasons: [] },
    { id: "research_ledger", available: true, reasons: [] },
    {
      id: "research_execution",
      available: false,
      reasons: ["No execution profile has passed its test."],
    },
  ],
  instructionSections: [
    { id: "preamble", label: "Pipeline instructions", text: "Pipeline rules." },
    {
      id: "about_researcher",
      label: "About you",
      text: "I study wages and write in British English.",
    },
  ],
  contextPreview: "",
  contextTruncated: false,
  ...fields,
});

beforeEach(() => {
  mocks.effectiveHarness.mockReset().mockResolvedValue(harness());
  mocks.harnessCatalog.mockReset().mockResolvedValue({
    modules: [
      { id: "paper_tools", name: "Paper tools" },
      { id: "own_writing", name: "Your writing" },
      { id: "research_ledger", name: "Research ledger" },
      { id: "research_execution", name: "Research execution" },
    ],
    presets: [],
  });
});

const open = (runtime: ConversationProvider = "openai-api") =>
  render(
    <WorkspaceContextInspector
      sessionId="conversation"
      runtime={runtime}
      workspaceName="Wages"
      onClose={() => {}}
      onOpenSettings={() => {}}
    />,
  );
const under = (heading: string) =>
  within(screen.getByRole("heading", { name: heading }).parentElement!);

it("shows the background note that is sent and only the tools that are on", async () => {
  open();
  expect(
    await screen.findByText("I study wages and write in British English."),
  ).toBeVisible();
  expect(
    screen.getByText("About you").closest("details")!.hasAttribute("open"),
  ).toBe(true);
  // Pipeline's own text is there to read, closed.
  expect(
    screen
      .getByText("Pipeline instructions")
      .closest("details")!
      .hasAttribute("open"),
  ).toBe(false);
  expect(screen.getByText("Pipeline rules.")).toBeInTheDocument();
  expect(
    under("Enabled tools")
      .getAllByRole("listitem")
      .map((item) => item.textContent),
  ).toEqual(["Read project files", "Paper tools"]);
  // Tools the profile never asked for aren't listed as missing either.
  expect(screen.queryByText("Not available")).toBeNull();
  expect(screen.queryByText(/own_writing|research_ledger/)).toBeNull();
  // Having no sources is said of the sources alone.
  expect(under("Sources").getByText(/^No sources yet\./)).toHaveTextContent(
    "Use + below the message box",
  );
});

it("shows the instructions in order, then the sources once", async () => {
  mocks.effectiveHarness.mockResolvedValue(
    harness({
      preset: {
        name: "Writing",
        instructions: "Draft and revise.",
        baseInstructions: "You are an editor.",
      },
      enabledModules: ["own_writing"],
      unavailableModules: ["research_execution"],
      instructionSections: [
        { id: "preamble", label: "Pipeline instructions", text: "Rules." },
        {
          id: "preset",
          label: "Preset instructions: Writing",
          text: "Draft and revise.",
        },
        {
          id: "field_conventions",
          label: "Project field and conventions",
          text: "Economics.",
        },
        { id: "own_writing", label: "Your writing", text: "Short sentences." },
        {
          id: "recipe",
          label: "Recipe: Theory audit (v2)",
          text: "Check each step.",
        },
        {
          id: "context",
          label: "Selected sources",
          text: "<workspace_context>encoded</workspace_context>",
        },
      ],
      contextPreview: "Paper: Wages and hours",
      contextTruncated: true,
    }),
  );
  open();
  await screen.findByText("Short sentences.");
  expect(
    [...document.querySelectorAll("summary")].map((row) => row.textContent),
  ).toEqual([
    "Base prompt",
    "Pipeline instructions",
    "Assistant profile: Writing",
    "Project field and conventions",
    "Your writing",
    "Guided task: Theory audit (v2)",
  ]);
  expect(under("Not available").getByRole("listitem")).toHaveTextContent(
    "Local analysis: No execution profile has passed its test.",
  );
  expect(
    under("Sources (shortened to fit)").getByText("Paper: Wages and hours"),
  ).toBeVisible();
  expect(screen.queryByText(/encoded/)).toBeNull();
  expect(screen.queryByText(/No sources yet/)).toBeNull();
});

it.each<[ConversationProvider, Record<string, unknown>, string[]]>([
  // An unfiled conversation with the Default profile.
  ["codex", { dynamicTools: [] }, ["Commands"]],
  ["local", { dynamicTools: [] }, []],
  [
    "openai-api",
    {
      webSearch: true,
      dynamicTools: [
        { name: "project_read" },
        { name: "project_edit" },
        { name: "web_search" },
        { name: "shell" },
      ],
    },
    ["Read and edit project files", "Web search", "Commands"],
  ],
  [
    "claude",
    { webSearch: true, dynamicTools: [{ name: "web_fetch" }] },
    ["Web search", "Commands, where this computer can run them"],
  ],
])(
  "names the tools %s has beyond its profile's modules",
  async (runtime, fields, expected) => {
    mocks.effectiveHarness.mockResolvedValue(
      harness({ enabledModules: [], ...fields }),
    );
    open(runtime);
    await screen.findByRole("heading", { name: "Enabled tools" });
    const tools = under("Enabled tools");
    expect(
      tools.queryAllByRole("listitem").map((item) => item.textContent),
    ).toEqual(expected);
    expect(tools.queryByText("None") !== null).toBe(expected.length === 0);
  },
);

it("reads nothing about a conversation until the panel is opened", async () => {
  const ignore = vi.fn();
  const inspectors = (inspector: "outline" | "context" | null) => (
    <WorkspaceInspectors
      inspector={inspector}
      sessionId="conversation"
      snapshot={null}
      running={false}
      contextBusy={false}
      runtime="codex"
      model=""
      effort=""
      outlineEntries={[]}
      selectedMessage={null}
      onJump={ignore}
      closeInspector={ignore}
      acceptSnapshot={ignore}
      saveCurrentDraft={() => Promise.resolve()}
      setError={ignore}
      onOpenSettings={ignore}
      onContextBusy={ignore}
      onEditHarness={ignore}
      onRefresh={() => Promise.resolve()}
      onBranch={() => Promise.resolve()}
    />
  );
  const view = render(inspectors(null));
  view.rerender(inspectors("outline"));
  expect(mocks.effectiveHarness).not.toHaveBeenCalled();
  expect(mocks.harnessCatalog).not.toHaveBeenCalled();
  view.rerender(inspectors("context"));
  await screen.findByText("I study wages and write in British English.");
  expect(mocks.effectiveHarness).toHaveBeenCalledExactlyOnceWith(
    "conversation",
  );
});
