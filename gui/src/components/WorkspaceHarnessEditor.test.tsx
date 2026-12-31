import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import WorkspaceHarnessEditor from "./WorkspaceHarnessEditor";
import type {
  ConversationSnapshot,
  SessionSnapshot,
} from "../lib/workbench/sessionTypes";
import type {
  EffectiveHarness,
  HarnessCatalog,
  HarnessPreset,
} from "../lib/workbench/harnessTypes";
import { CATALOG } from "./harness-editor/harnessHelpers.test";

const mocks = vi.hoisted(() => ({
  nativePromptCatalog: vi.fn(),
  harnessCatalog: vi.fn(),
  effectiveHarness: vi.fn(),
  getWorkspaceConfig: vi.fn(),
  saveWorkspaceConfig: vi.fn(),
  clonePreset: vi.fn(),
  updatePreset: vi.fn(),
  sessionSnapshot: vi.fn(),
  updateSession: vi.fn(),
  confirmDialog: vi.fn(),
}));
vi.mock("../lib/workbench/conversationClient", () => ({
  conversationClient: mocks,
}));
vi.mock("../lib/workbench/harnessClient", () => ({ harnessClient: mocks }));
vi.mock("./DialogService", () => ({
  confirmDialog: mocks.confirmDialog,
  notify: vi.fn(),
}));

const builtIn = (
  id: string,
  name: string,
  instructions: string,
  modules: string[],
): HarnessPreset => ({
  id,
  workspaceId: null,
  name,
  description: `${name} description`,
  instructions,
  modules,
  builtIn: true,
  sourcePresetId: null,
  revision: 1,
});

const custom: HarnessPreset = {
  id: "preset-custom",
  workspaceId: "workspace",
  name: "My audit",
  description: "Mine",
  instructions: "Check the estimand.",
  modules: ["paper_context", "paper_tools", "research_execution"],
  builtIn: false,
  sourcePresetId: "empirical_audit",
  revision: 2,
};

function catalog(): HarnessCatalog {
  return {
    schemaVersion: 1,
    toolCatalogVersion: 4,
    modules: CATALOG,
    promptLayers: [
      {
        id: "preamble",
        label: "Pipeline Workspace instructions",
        text: "Always preserve the native base prompt.",
      },
    ],
    presets: [
      builtIn("plain", "Default", "", []),
      builtIn(
        "research_assistant",
        "Research assistant",
        "State the question precisely.",
        [
          "paper_context",
          "paper_tools",
          "research_ledger",
          "evidence_inspector",
        ],
      ),
      builtIn("empirical_audit", "Empirical audit", "Identify the estimand.", [
        "paper_context",
        "paper_tools",
        "research_ledger",
        "research_execution",
        "results_inspector",
        "evidence_inspector",
      ]),
      custom,
    ],
  };
}

function effective(presetId = "empirical_audit"): EffectiveHarness {
  const preset = catalog().presets.find((item) => item.id === presetId)!;
  return {
    schemaVersion: 1,
    sessionId: "session",
    workspaceId: "workspace",
    preset,
    mode: "inspect",
    webSearch: false,
    commandNetwork: true,
    permissionProfile: "workbench-inspect-network",
    contextBudgetBytes: 262144,
    enabledModules: preset.modules.filter((id) => id !== "research_execution"),
    unavailableModules: preset.modules.includes("research_execution")
      ? ["research_execution"]
      : [],
    diagnostics: [],
    developerInstructions: "preamble\n\npreset",
    contextPreview: "",
    contextTruncated: false,
    dynamicTools: [{ name: "workbench_paper_read" }],
    fingerprint: "fingerprint-b",
    valueSources: {
      mode: "builtIn",
      commandNetwork: "conversation",
      contextBudgetBytes: "global",
      webSearch: "builtIn",
    },
    moduleAvailability: CATALOG.map((module) =>
      module.id === "research_execution"
        ? {
            id: module.id,
            available: false,
            reasons: [
              "Needs Allow edits.",
              "Needs an execution profile that has passed its test.",
            ],
          }
        : { id: module.id, available: true, reasons: [] },
    ),
    instructionSections: [
      { id: "preamble", label: "Pipeline instructions", text: "preamble" },
      {
        id: "preset",
        label: "Preset instructions: Empirical audit",
        text: "preset",
      },
    ],
  };
}

function snapshot(presetId = "empirical_audit"): ConversationSnapshot {
  return {
    workspace: {
      id: "workspace",
      name: "Local research",
      root: "/research",
      rootIdentity: null,
      settingsRevision: 1,
      revision: 1,
      archivedAt: null,
      missingRootAt: null,
      createdAt: "now",
      updatedAt: "now",
    },
    session: {
      id: "session",
      workspaceId: "workspace",
      paperId: null,
      title: "Question",
      presetId,
      overrides: { commandNetwork: false },
      draft: "",
      revision: 3,
      archivedAt: null,
      createdAt: "now",
      updatedAt: "now",
    },
    sequence: 1,
    activeBinding: {
      id: "binding",
      sessionId: "session",
      runtimeNamespace: "ns",
      providerThreadId: "thread",
      incarnation: 1,
      createdAt: "now",
      retiredAt: null,
      retirementReason: null,
      harnessFingerprint: "fingerprint-a",
      instructionSources: ["AGENTS.md"],
    },
    turns: [],
    items: [],
  };
}

beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  mocks.nativePromptCatalog.mockResolvedValue({
    installedVersion: "0.153.4",
    sources: [
      {
        path: "/codex/models_cache.json",
        origin: "codex",
        clientVersion: "0.153.4",
        fetchedAt: "today",
        models: [
          {
            model: "model-a",
            template: "Cached base template",
            templateField: "model_messages.instructions_template",
            sections: [],
          },
        ],
      },
    ],
    diagnostics: [],
  });
  mocks.harnessCatalog.mockResolvedValue(catalog());
  mocks.effectiveHarness.mockResolvedValue(effective());
  mocks.getWorkspaceConfig.mockImplementation(
    async (workspaceId: string | null) =>
      workspaceId
        ? {
            scopeKey: "workspace",
            workspaceId,
            schemaVersion: 1,
            body: { commandNetwork: true },
            revision: 4,
            updatedAt: "now",
          }
        : {
            scopeKey: "global",
            workspaceId: null,
            schemaVersion: 1,
            body: { contextBudgetBytes: 262144 },
            revision: 2,
            updatedAt: "now",
          },
  );
  mocks.saveWorkspaceConfig.mockResolvedValue({});
  mocks.sessionSnapshot.mockImplementation(async () => snapshot());
  mocks.updateSession.mockImplementation(
    async (request: {
      presetId?: string;
      overrides?: Record<string, unknown>;
    }) => ({
      record: {
        ...snapshot().session,
        presetId: request.presetId ?? "empirical_audit",
        overrides: request.overrides ?? {},
      },
      sequence: 2,
    }),
  );
  mocks.clonePreset.mockResolvedValue({
    ...custom,
    id: "preset-new",
    name: "Empirical audit copy",
    revision: 1,
  });
  mocks.updatePreset.mockResolvedValue({ ...custom, revision: 3 });
  mocks.confirmDialog.mockResolvedValue(true);
});
afterEach(cleanup);

/** Opens a ui/Select by its name and picks an option. */
function choose(name: string, option: string) {
  fireEvent.click(screen.getByRole("combobox", { name }));
  fireEvent.click(screen.getByRole("option", { name: option }));
}

function renderEditor(
  props: Partial<{
    snapshot: ConversationSnapshot;
    onSnapshot: (next: SessionSnapshot) => void;
    onClose: () => void;
  }> = {},
) {
  return render(
    <WorkspaceHarnessEditor
      snapshot={props.snapshot ?? snapshot()}
      onSnapshot={props.onSnapshot ?? vi.fn()}
      onClose={props.onClose ?? vi.fn()}
    />,
  );
}

it("lists presets, opens the preset in use as read-only, and flags the successor thread", async () => {
  renderEditor();
  const heading = await screen.findByRole("heading", {
    name: "Empirical audit",
  });
  expect(heading).toBeInTheDocument();
  expect(screen.getByText("In use by this conversation")).toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Use in this conversation" }),
  ).not.toBeInTheDocument();
  expect(screen.getByTestId("preset-summary")).toHaveTextContent(
    "Adds paper context, notes and sources, local analysis.",
  );
  expect(screen.getAllByText("In use")).toHaveLength(1);
  expect(
    screen.getByText(/Your next message starts fresh/),
  ).toBeInTheDocument();
  expect(screen.getByText("Your profiles")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: /My audit/ })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("tab", { name: "Tools and context" }));
  expect(screen.getByRole("switch", { name: "Local analysis" })).toBeDisabled();
  expect(screen.getByText(/Needs Allow edits/)).toBeInTheDocument();
});

it("clones a built-in through a named dialog and switches the conversation to the copy", async () => {
  const onSnapshot = vi.fn();
  renderEditor({ onSnapshot });
  await screen.findByRole("heading", { name: "Empirical audit" });
  fireEvent.click(screen.getByRole("button", { name: "Duplicate profile" }));
  const dialog = await screen.findByRole("dialog");
  const input = within(dialog).getByRole("textbox");
  fireEvent.change(input, { target: { value: "Field audit" } });
  fireEvent.click(
    within(dialog).getByRole("button", { name: "Create profile" }),
  );
  await waitFor(() =>
    expect(mocks.clonePreset).toHaveBeenCalledWith(
      expect.objectContaining({
        workspaceId: "workspace",
        sourcePresetId: "empirical_audit",
        name: "Field audit",
      }),
    ),
  );
  await waitFor(() =>
    expect(mocks.updateSession).toHaveBeenCalledWith(
      expect.objectContaining({ presetId: "preset-new", expectedRevision: 3 }),
    ),
  );
  expect(onSnapshot).toHaveBeenCalled();
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
});

it("edits a custom preset as a draft, saves with the expected revision, and guards navigation", async () => {
  renderEditor();
  await screen.findByRole("heading", { name: "Empirical audit" });
  fireEvent.click(screen.getByRole("button", { name: /My audit/ }));
  const name = await screen.findByLabelText("Profile name");
  expect(name).toHaveValue("My audit");
  expect(screen.getByText("based on Empirical audit")).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Additional instructions"), {
    target: { value: "Check the estimand. <workspace_context>" },
  });
  expect(
    screen.getByText(/Don’t use <workspace_context> in instructions/),
  ).toBeInTheDocument();
  fireEvent.click(screen.getByRole("tab", { name: "Tools and context" }));
  expect(screen.queryByRole("switch", { name: /Evidence|Results/ })).toBeNull();
  fireEvent.click(
    screen.getByRole("radio", { name: "Manuscript and findings" }),
  );
  expect(screen.getByText("Unsaved")).toBeInTheDocument();
  expect(
    screen.getByRole("button", { name: "Use in this conversation" }),
  ).toBeDisabled();

  mocks.confirmDialog.mockResolvedValueOnce(false);
  fireEvent.click(screen.getByRole("button", { name: /^Default/ }));
  await waitFor(() => expect(mocks.confirmDialog).toHaveBeenCalled());
  expect(screen.getByLabelText("Profile name")).toBeInTheDocument();

  fireEvent.click(screen.getByRole("button", { name: "Save profile" }));
  await waitFor(() =>
    expect(mocks.updatePreset).toHaveBeenCalledWith(
      expect.objectContaining({
        presetId: "preset-custom",
        expectedRevision: 2,
        name: "My audit",
        instructions: "Check the estimand. <workspace_context>",
        modules: ["paper_context", "research_ledger", "evidence_inspector"],
      }),
    ),
  );
});

it("keeps unsaved edits and says so when the profile changed elsewhere", async () => {
  renderEditor();
  await screen.findByRole("heading", { name: "Empirical audit" });
  fireEvent.click(screen.getByRole("button", { name: /My audit/ }));
  await screen.findByLabelText("Profile name");
  fireEvent.change(screen.getByLabelText("Additional instructions"), {
    target: { value: "Check the instrument." },
  });
  /** The profiles as the next read finds them. */
  const store = (changed: Partial<HarnessPreset>) => {
    const next = catalog();
    const saved = { ...custom, ...changed };
    next.presets = next.presets.map((preset) =>
      preset.id === custom.id ? saved : preset,
    );
    mocks.harnessCatalog.mockResolvedValue(next);
    return saved;
  };
  store({ instructions: "Check the sample.", revision: 5 });
  // Another action in the editor reads the profiles again.
  fireEvent.click(screen.getByRole("tab", { name: "Tools and context" }));
  fireEvent.click(
    screen.getByRole("button", { name: "Allow edits in this conversation" }),
  );
  expect(
    await screen.findByText(/This profile changed elsewhere/),
  ).toBeInTheDocument();
  fireEvent.click(screen.getByRole("tab", { name: "System prompt" }));
  expect(screen.getByLabelText("Additional instructions")).toHaveValue(
    "Check the instrument.",
  );

  mocks.updatePreset.mockImplementation(async (request) =>
    store({ instructions: request.instructions, revision: 6 }),
  );
  fireEvent.click(screen.getByRole("button", { name: "Save profile" }));
  await waitFor(() =>
    expect(screen.queryByText("Unsaved")).not.toBeInTheDocument(),
  );
  expect(mocks.updatePreset).toHaveBeenCalledWith(
    expect.objectContaining({
      expectedRevision: 5,
      instructions: "Check the instrument.",
    }),
  );
  expect(screen.queryByText(/This profile changed elsewhere/)).toBeNull();
  expect(screen.getByLabelText("Additional instructions")).toHaveValue(
    "Check the instrument.",
  );
});

it("restores a clone from its source after confirmation, keeping the name", async () => {
  renderEditor();
  await screen.findByRole("heading", { name: "Empirical audit" });
  fireEvent.click(screen.getByRole("button", { name: /My audit/ }));
  fireEvent.click(
    await screen.findByRole("button", { name: "Restore from Empirical audit" }),
  );
  await waitFor(() =>
    expect(mocks.updatePreset).toHaveBeenCalledWith(
      expect.objectContaining({
        presetId: "preset-custom",
        expectedRevision: 2,
        name: "My audit",
        instructions: "Identify the estimand.",
        modules: catalog().presets.find(
          (preset) => preset.id === "empirical_audit",
        )!.modules,
      }),
    ),
  );
  expect(mocks.confirmDialog).toHaveBeenCalledWith(
    expect.stringContaining("Empirical audit"),
    expect.objectContaining({ destructive: true }),
  );
});

it("shows the inheritance table with the winning scope and writes to global, workspace, and conversation scopes", async () => {
  renderEditor();
  await screen.findByRole("heading", { name: "Empirical audit" });
  fireEvent.click(screen.getByRole("button", { name: /^Access/ }));
  const table = await screen.findByRole("table");
  expect(within(table).getByText("Web search")).toBeInTheDocument();
  expect(screen.queryByText("Browser interaction")).not.toBeInTheDocument();
  const rows = within(table).getAllByRole("row");
  const budgetRow = rows.find((row) =>
    within(row).queryByText("Source text limit"),
  )!;
  const winning = within(budgetRow)
    .getAllByRole("cell")
    .filter((cell) => cell.dataset.winning);
  expect(winning).toHaveLength(1);
  expect(
    within(winning[0]).getByRole("combobox", {
      name: "Source text limit (All projects)",
    }),
  ).toHaveTextContent("256 KiB");

  fireEvent.click(
    within(table).getByRole("button", {
      name: "Inherit Internet access for commands for Project",
    }),
  );
  await waitFor(() =>
    expect(mocks.saveWorkspaceConfig).toHaveBeenCalledWith(
      expect.objectContaining({
        workspaceId: "workspace",
        expectedRevision: 4,
        body: {},
      }),
    ),
  );

  choose("Source text limit (All projects)", "16 KiB");
  await waitFor(() =>
    expect(mocks.saveWorkspaceConfig).toHaveBeenCalledWith(
      expect.objectContaining({
        workspaceId: null,
        expectedRevision: 2,
        body: { contextBudgetBytes: 16384 },
      }),
    ),
  );

  fireEvent.click(
    within(table).getByRole("button", {
      name: "Set File changes allowed for This conversation",
    }),
  );
  await waitFor(() =>
    expect(mocks.updateSession).toHaveBeenCalledWith(
      expect.objectContaining({
        overrides: { commandNetwork: false, mode: "inspect" },
      }),
    ),
  );

  fireEvent.click(
    within(table).getByRole("button", {
      name: "Inherit Internet access for commands for This conversation",
    }),
  );
  await waitFor(() =>
    expect(mocks.updateSession).toHaveBeenCalledWith(
      expect.objectContaining({ overrides: {} }),
    ),
  );

  expect(
    within(table).queryByLabelText("Web search (All projects)"),
  ).not.toBeInTheDocument();
  expect(
    within(table).getByRole("button", {
      name: "Set Web search for All projects",
    }),
  ).toBeEnabled();
});

it("offers to switch an inspect conversation to Edit beside an execution module", async () => {
  renderEditor();
  await screen.findByRole("heading", { name: "Empirical audit" });
  fireEvent.click(screen.getByRole("tab", { name: "Tools and context" }));
  fireEvent.click(
    screen.getByRole("button", { name: "Allow edits in this conversation" }),
  );
  await waitFor(() =>
    expect(mocks.updateSession).toHaveBeenCalledWith(
      expect.objectContaining({
        overrides: { commandNetwork: false, mode: "edit" },
      }),
    ),
  );
});

it("renders the effective preview as labelled bands", async () => {
  renderEditor();
  await screen.findByRole("heading", { name: "Empirical audit" });
  fireEvent.click(
    screen.getByRole("button", { name: /What the assistant receives/ }),
  );
  // The Instructions tab also previews these bands, so wait for the panel itself first.
  await screen.findByRole("heading", {
    name: "What the assistant receives",
    level: 2,
  });
  expect(screen.getByText("Pipeline instructions")).toBeInTheDocument();
  expect(
    screen.getByText("Preset instructions: Empirical audit"),
  ).toBeInTheDocument();
  expect(screen.getByText("Local analysis · unavailable")).toBeInTheDocument();
  expect(screen.getByText("AGENTS.md")).toBeInTheDocument();
});

it("disables workspace-scope cells for an unfiled conversation", async () => {
  const unfiled = snapshot();
  unfiled.workspace = null;
  unfiled.session.workspaceId = null;
  mocks.effectiveHarness.mockResolvedValue({
    ...effective(),
    workspaceId: null,
  });
  renderEditor({ snapshot: unfiled });
  await screen.findByRole("heading", { name: "Empirical audit" });
  expect(mocks.getWorkspaceConfig).toHaveBeenCalledTimes(1);
  fireEvent.click(screen.getByRole("button", { name: /^Access/ }));
  const table = await screen.findByRole("table");
  expect(
    within(table).queryByRole("button", {
      name: "Set File changes allowed for Project",
    }),
  ).not.toBeInTheDocument();
  expect(
    within(table).getByRole("button", {
      name: "Set File changes allowed for All projects",
    }),
  ).toBeInTheDocument();
});

it("shows the Default profile’s prompt layers honestly and keeps the built-in read-only", async () => {
  mocks.effectiveHarness.mockResolvedValue(effective("plain"));
  renderEditor({ snapshot: snapshot("plain") });
  await screen.findByRole("heading", { name: "Default", level: 2 });
  expect(screen.getByTestId("system-prompt-note")).toHaveTextContent(
    "Keeps Codex’s built-in base prompt and adds Pipeline’s instructions.",
  );
  expect(screen.getByRole("combobox", { name: "Base prompt" })).toBeDisabled();
  expect(
    screen.getByRole("combobox", { name: "Base prompt" }),
  ).toHaveTextContent("Use Codex default");
  expect(
    await screen.findByLabelText("Codex native base prompt"),
  ).toHaveTextContent("Cached base template");
  expect(
    screen.queryByRole("textbox", { name: "Additional instructions" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Save profile" }),
  ).not.toBeInTheDocument();
});

it("names the Default profile the same on Claude Code and names whose base prompt it keeps", async () => {
  const claude = snapshot("plain");
  claude.session.overrides = { runtime: "claude" };
  mocks.effectiveHarness.mockResolvedValue(effective("plain"));
  renderEditor({ snapshot: claude });
  await screen.findByRole("heading", { name: "Default", level: 2 });
  expect(screen.getByTestId("system-prompt-note")).toHaveTextContent(
    "Keeps Claude Code’s built-in base prompt and adds Pipeline’s instructions.",
  );
  expect(
    screen.getByRole("combobox", { name: "Base prompt" }),
  ).toHaveTextContent("Use Claude Code default");
});

it("marks profiles that replace the base prompt and says what an API connection receives", async () => {
  const writing: HarnessPreset = {
    ...builtIn("writing", "Writing", "", ["paper_context", "paper_tools"]),
    baseInstructions: "You are a writing and editing partner.",
  };
  mocks.harnessCatalog.mockResolvedValue({
    ...catalog(),
    presets: [...catalog().presets, writing],
  });
  mocks.effectiveHarness.mockResolvedValue({ ...effective(), preset: writing });
  const api = snapshot("writing");
  api.session.overrides = { runtime: "openai-api" };
  renderEditor({ snapshot: api });
  await screen.findByRole("heading", { name: "Writing", level: 2 });
  expect(screen.getByRole("button", { name: /^Writing/ })).toHaveTextContent(
    "Replaces base prompt",
  );
  expect(
    screen.getByRole("button", { name: /^Empirical audit/ }),
  ).not.toHaveTextContent("Replaces base prompt");
  expect(screen.getByTestId("system-prompt-note")).toHaveTextContent(
    "Uses this profile’s prompt as the base prompt, followed by Pipeline’s instructions.",
  );
});

it("creates a blank profile for all Workspaces and selects it", async () => {
  renderEditor();
  await screen.findByRole("heading", { name: "Empirical audit" });
  fireEvent.click(screen.getByRole("button", { name: "New profile" }));
  const dialog = await screen.findByRole("dialog");
  fireEvent.change(within(dialog).getByLabelText("Profile name"), {
    target: { value: "General writer" },
  });
  choose("Available in", "All projects");
  fireEvent.click(
    within(dialog).getByRole("button", { name: "Create profile" }),
  );
  await waitFor(() =>
    expect(mocks.clonePreset).toHaveBeenCalledWith(
      expect.objectContaining({
        workspaceId: null,
        sourcePresetId: "plain",
        name: "General writer",
      }),
    ),
  );
  await waitFor(() =>
    expect(mocks.updateSession).toHaveBeenCalledWith(
      expect.objectContaining({ presetId: "preset-new" }),
    ),
  );
});

it("searches profiles by name and description", async () => {
  renderEditor();
  await screen.findByRole("heading", { name: "Empirical audit" });
  fireEvent.change(screen.getByLabelText("Search assistant profiles"), {
    target: { value: "Mine" },
  });
  expect(screen.getByRole("button", { name: /My audit/ })).toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: /^Default/ }),
  ).not.toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Search assistant profiles"), {
    target: { value: "No such profile" },
  });
  expect(screen.getByText("No matches.")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Clear search" }));
  expect(screen.getByLabelText("Search assistant profiles")).toHaveValue("");
});

it("discards a draft when navigating away and does not resurrect it on return", async () => {
  renderEditor();
  await screen.findByRole("heading", { name: "Empirical audit" });
  fireEvent.click(screen.getByRole("button", { name: /My audit/ }));
  await screen.findByLabelText("Profile name");
  fireEvent.change(await screen.findByLabelText("Additional instructions"), {
    target: { value: "Unsaved prompt" },
  });
  fireEvent.click(screen.getByRole("button", { name: /^Default/ }));
  await screen.findByRole("heading", { name: "Default", level: 2 });
  fireEvent.click(screen.getByRole("button", { name: /My audit/ }));
  await screen.findByLabelText("Profile name");
  expect(
    screen.getByRole("textbox", { name: "Additional instructions" }),
  ).toHaveValue("Check the estimand.");
});

it("retains the creation dialog and name when saving fails", async () => {
  mocks.clonePreset.mockRejectedValueOnce(new Error("Couldn’t save profile"));
  renderEditor();
  await screen.findByRole("heading", { name: "Empirical audit" });
  fireEvent.click(screen.getByRole("button", { name: "New profile" }));
  const dialog = await screen.findByRole("dialog");
  fireEvent.change(within(dialog).getByLabelText("Profile name"), {
    target: { value: "Keep this name" },
  });
  fireEvent.click(
    within(dialog).getByRole("button", { name: "Create profile" }),
  );
  expect(await within(dialog).findByRole("alert")).toHaveTextContent(
    "Couldn’t save profile",
  );
  expect(within(dialog).getByLabelText("Profile name")).toHaveValue(
    "Keep this name",
  );
  expect(mocks.updateSession).not.toHaveBeenCalled();
});

it("saves a replacement separately from supplemental instructions and explicitly restores inheritance", async () => {
  renderEditor();
  await screen.findByRole("heading", { name: "Empirical audit" });
  fireEvent.click(screen.getByRole("button", { name: /My audit/ }));
  await screen.findByLabelText("Profile name");
  await screen.findByRole("combobox", { name: "Base prompt" });
  choose("Base prompt", "Replace base prompt");
  expect(screen.getByRole("button", { name: "Save profile" })).toBeDisabled();
  fireEvent.change(screen.getByLabelText("Replacement base prompt"), {
    target: { value: "You are a writing partner." },
  });
  const saved = {
    ...custom,
    baseInstructions: "You are a writing partner.",
    revision: 3,
  };
  mocks.harnessCatalog.mockResolvedValue({
    ...catalog(),
    presets: [...catalog().presets.filter((p) => p.id !== custom.id), saved],
  });
  fireEvent.click(screen.getByRole("button", { name: "Save profile" }));
  await waitFor(() =>
    expect(mocks.updatePreset).toHaveBeenCalledWith(
      expect.objectContaining({
        basePrompt: { mode: "replace", text: "You are a writing partner." },
        instructions: custom.instructions,
      }),
    ),
  );
  await waitFor(() =>
    expect(screen.queryByText("Unsaved")).not.toBeInTheDocument(),
  );
  choose("Base prompt", "Use Codex default");
  fireEvent.click(screen.getByRole("button", { name: "Save profile" }));
  await waitFor(() =>
    expect(mocks.updatePreset).toHaveBeenLastCalledWith(
      expect.objectContaining({
        basePrompt: { mode: "codexDefault" },
        expectedRevision: 3,
      }),
    ),
  );
});

it("lets a custom profile start from a viewable native template with its provenance", async () => {
  renderEditor();
  await screen.findByRole("heading", { name: "Empirical audit" });
  fireEvent.click(screen.getByRole("button", { name: /My audit/ }));
  await screen.findByLabelText("Profile name");
  fireEvent.click(await screen.findByText("Built-in prompt templates"));
  expect(
    await screen.findByLabelText("Codex native base prompt"),
  ).toHaveTextContent("Cached base template");
  expect(
    screen.getByText(/may differ from the prompts Pipeline uses/),
  ).toBeVisible();
  fireEvent.click(
    screen.getByRole("button", { name: "Use this template as replacement" }),
  );
  expect(
    screen.getByRole("combobox", { name: "Base prompt" }),
  ).toHaveTextContent("Replace base prompt");
  expect(screen.getByLabelText("Replacement base prompt")).toHaveValue(
    "Cached base template",
  );
  expect(screen.getByLabelText("Additional instructions")).toHaveValue(
    custom.instructions,
  );
});

it("keeps replacement editing available when the cache cannot be read", async () => {
  mocks.nativePromptCatalog.mockRejectedValue(new Error("Cache unavailable"));
  renderEditor();
  await screen.findByRole("heading", { name: "Empirical audit" });
  fireEvent.click(screen.getByRole("button", { name: /My audit/ }));
  await screen.findByLabelText("Profile name");
  fireEvent.click(await screen.findByText("Built-in prompt templates"));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Cache unavailable",
  );
  choose("Base prompt", "Replace base prompt");
  fireEvent.change(screen.getByLabelText("Replacement base prompt"), {
    target: { value: "My base prompt" },
  });
  expect(screen.getByRole("button", { name: "Save profile" })).toBeEnabled();
});
