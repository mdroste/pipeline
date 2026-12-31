import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import WorkspaceRecipesPanel from "./WorkspaceRecipesPanel";
import { chooseOption, selectValue } from "../test/selectHelpers";
import type { ConversationSnapshot } from "../lib/workbench/sessionTypes";
import type { RecipeRun, ResearchRecipe } from "../lib/workbench/releaseTypes";

const mocks = vi.hoisted(() => ({
  listRecipes: vi.fn(),
  listRecipeRuns: vi.fn(),
  checkRecipeInputs: vi.fn(),
  cloneRecipe: vi.fn(),
  updateRecipe: vi.fn(),
  completeRecipe: vi.fn(),
  startRecipe: vi.fn(),
  promptDialog: vi.fn(),
  confirmDialog: vi.fn(),
  sessionSnapshot: vi.fn(),
  updateSession: vi.fn(),
}));
vi.mock("../lib/workbench/recipeClient", () => ({ recipeClient: mocks }));
vi.mock("../lib/workbench/conversationClient", () => ({
  conversationClient: {
    sessionSnapshot: mocks.sessionSnapshot,
    updateSession: mocks.updateSession,
  },
}));
vi.mock("./DialogService", () => ({
  promptDialog: mocks.promptDialog,
  confirmDialog: mocks.confirmDialog,
}));

const recipe = (overrides: Partial<ResearchRecipe>): ResearchRecipe => ({
  id: "recipe",
  workspaceId: "ws",
  sourceRecipeId: null,
  name: "Recipe",
  description: "",
  instructions: "",
  requiredInputs: [],
  requiredTools: [],
  suggestedPermissionMode: "inspect",
  expectedChecks: [],
  version: 1,
  revision: 1,
  builtIn: false,
  ...overrides,
});
const editRecipe = recipe({
  id: "a",
  name: "Edit recipe",
  suggestedPermissionMode: "edit",
});
const inspectRecipe = recipe({ id: "b", name: "Inspect recipe" });
const snapshot = {
  session: { id: "s1", workspaceId: "ws", overrides: {} },
} as unknown as ConversationSnapshot;
const guidedTask = () => screen.getByRole("combobox", { name: "Guided task" });
const panel = () => (
  <WorkspaceRecipesPanel
    snapshot={snapshot}
    onSnapshot={vi.fn()}
    onError={vi.fn()}
  />
);

beforeEach(() => {
  vi.clearAllMocks();
  mocks.listRecipes.mockResolvedValue([editRecipe, inspectRecipe]);
  mocks.listRecipeRuns.mockResolvedValue([]);
  mocks.checkRecipeInputs.mockResolvedValue([]);
});

it("names a recipe copy in an in-app prompt and aborts when cancelled", async () => {
  render(panel());
  const copy = await screen.findByRole("button", { name: "Copy and edit" });
  mocks.promptDialog.mockResolvedValueOnce(null);
  fireEvent.click(copy);
  await waitFor(() =>
    expect(mocks.promptDialog).toHaveBeenCalledWith(
      expect.any(String),
      expect.objectContaining({ defaultValue: "Edit recipe copy" }),
    ),
  );
  expect(mocks.cloneRecipe).not.toHaveBeenCalled();

  mocks.promptDialog.mockResolvedValueOnce("  My recipe  ");
  mocks.cloneRecipe.mockResolvedValue(recipe({ id: "c", name: "My recipe" }));
  await waitFor(() => expect(copy).toBeEnabled());
  fireEvent.click(copy);
  await waitFor(() =>
    expect(mocks.cloneRecipe).toHaveBeenCalledWith({
      workspaceId: "ws",
      sourceRecipeId: "a",
      name: "My recipe",
    }),
  );
});

it("resets the custom recipe form when another recipe is selected", async () => {
  mocks.updateRecipe.mockResolvedValue({});
  render(panel());
  fireEvent.click(await screen.findByText("Edit custom guided task"));
  const mode = () =>
    selectValue(screen.getByRole("combobox", { name: "Suggested access" }));
  expect(mode()).toBe("edit");
  await chooseOption(userEvent.setup(), guidedTask(), /^Inspect recipe/);
  expect(mode()).toBe("inspect");
  fireEvent.click(screen.getByRole("button", { name: "Save guided task" }));
  await waitFor(() =>
    expect(mocks.updateRecipe).toHaveBeenCalledWith(
      expect.objectContaining({
        recipeId: "b",
        name: "Inspect recipe",
        suggestedPermissionMode: "inspect",
      }),
    ),
  );
});

it("labels every field of the custom recipe form and saves what they hold", async () => {
  mocks.updateRecipe.mockResolvedValue({});
  render(panel());
  fireEvent.click(await screen.findByText("Edit custom guided task"));
  const field = (name: string) => screen.getByRole("textbox", { name });
  expect(field("Name")).toHaveValue("Edit recipe");
  fireEvent.change(field("Description"), { target: { value: "Checks" } });
  fireEvent.change(field("Instructions"), { target: { value: "Run it" } });
  fireEvent.change(field("Required inputs (one per line)"), {
    target: { value: "data.csv\n\n  codebook.pdf " },
  });
  fireEvent.change(field("Required tools (one per line)"), {
    target: { value: "stata" },
  });
  fireEvent.change(field("Expected checks (one per line)"), {
    target: { value: "robustness" },
  });
  await chooseOption(
    userEvent.setup(),
    screen.getByRole("combobox", { name: "Suggested access" }),
    "Read only",
  );
  const save = screen.getByRole("button", { name: "Save guided task" });
  expect(save).toHaveClass("ui-button--primary");
  fireEvent.click(save);
  await waitFor(() =>
    expect(mocks.updateRecipe).toHaveBeenCalledWith({
      recipeId: "a",
      expectedRevision: 1,
      name: "Edit recipe",
      description: "Checks",
      instructions: "Run it",
      requiredInputs: ["data.csv", "codebook.pdf"],
      requiredTools: ["stata"],
      suggestedPermissionMode: "inspect",
      expectedChecks: ["robustness"],
    }),
  );
});

it("shows input checks only for the recipe selected now", async () => {
  const pending: Record<string, (checks: unknown[]) => void> = {};
  mocks.checkRecipeInputs.mockImplementation(
    (_session: string, recipeId: string) =>
      new Promise((resolve) => (pending[recipeId] = resolve)),
  );
  render(panel());
  await screen.findByText("Edit custom guided task");
  await waitFor(() => expect(pending.a).toBeDefined());
  await chooseOption(userEvent.setup(), guidedTask(), /^Inspect recipe/);
  await waitFor(() => expect(pending.b).toBeDefined());
  const check = (input: string) => ({ input, available: true, detail: "" });
  await act(async () => pending.b([check("inspect_input")]));
  // The earlier recipe's slower answer arrives last and must be ignored.
  await act(async () => pending.a([check("edit_input")]));
  expect(screen.getByText("Inspect input")).toBeInTheDocument();
  expect(screen.queryByText("Edit input")).not.toBeInTheDocument();
});

it("records the unresolved issues typed next to the checks", async () => {
  const active: RecipeRun = {
    id: "run",
    workspaceId: "ws",
    sessionId: "s1",
    recipe: recipe({ id: "a", expectedChecks: ["robustness"] }),
    status: "active",
    artifacts: [],
    checks: [],
    unresolvedIssues: [],
    missingEvidence: [],
    startedAt: "t",
    completedAt: null,
  };
  mocks.listRecipeRuns.mockResolvedValue([active]);
  mocks.completeRecipe.mockResolvedValue({});
  render(panel());
  fireEvent.change(
    await screen.findByRole("textbox", {
      name: "Unresolved issues, one per line",
    }),
    { target: { value: "Clustered errors\n\n  Missing appendix  " } },
  );
  fireEvent.click(screen.getByRole("button", { name: "Record completion" }));
  await waitFor(() =>
    expect(mocks.completeRecipe).toHaveBeenCalledWith(
      expect.objectContaining({
        recipeRunId: "run",
        unresolvedIssues: ["Clustered errors", "Missing appendix"],
      }),
    ),
  );
  // The runs that belong to the task are chosen where they are stored.
  expect(mocks.completeRecipe.mock.calls[0][0]).not.toHaveProperty("artifacts");
});

describe("recipes and Access mode", () => {
  const session = (overrides: Record<string, unknown>) => ({
    session: { id: "s1", workspaceId: "ws", overrides, revision: 3 },
  });
  const sentOverrides = () =>
    mocks.updateSession.mock.calls.at(-1)?.[0].overrides;
  const panelWith = (overrides: Record<string, unknown>) => (
    <WorkspaceRecipesPanel
      snapshot={session(overrides) as unknown as ConversationSnapshot}
      effectiveMode="inspect"
      onSnapshot={vi.fn()}
      onError={vi.fn()}
    />
  );
  beforeEach(() => {
    mocks.updateSession.mockResolvedValue({ record: {}, sequence: 1 });
    mocks.startRecipe.mockResolvedValue({});
  });

  it("asks before a guided task allows edits, in the Access selector’s words, and keeps the mode when declined", async () => {
    mocks.sessionSnapshot.mockResolvedValue(session({ webSearch: true }));
    mocks.confirmDialog.mockResolvedValue(false);
    render(panelWith({ webSearch: true }));
    expect(
      (await screen.findByText("Suggested access", { selector: "dt" }))
        .parentElement,
    ).toHaveTextContent("Ask before changes");
    fireEvent.click(
      screen.getByRole("button", { name: "Use in this conversation" }),
    );
    await waitFor(() => expect(mocks.startRecipe).toHaveBeenCalled());
    expect(mocks.confirmDialog).toHaveBeenCalledWith(
      expect.stringContaining("Ask before changes"),
      expect.objectContaining({
        title: "Change access for this guided task?",
        confirmLabel: "Switch to Ask before changes",
        cancelLabel: "Keep Read only",
      }),
    );
    expect(sentOverrides()).toEqual({ webSearch: true, recipeId: "a" });
    expect(mocks.updateSession).toHaveBeenCalledWith(
      expect.objectContaining({ expectedRevision: 3 }),
    );
  });

  it("records the earlier mode when the user allows edits", async () => {
    mocks.sessionSnapshot.mockResolvedValue(session({}));
    mocks.confirmDialog.mockResolvedValue(true);
    render(panelWith({}));
    fireEvent.click(
      await screen.findByRole("button", { name: "Use in this conversation" }),
    );
    await waitFor(() => expect(mocks.startRecipe).toHaveBeenCalled());
    expect(sentOverrides()).toEqual({
      recipeId: "a",
      mode: "edit",
      recipePriorMode: null,
      recipeSetMode: "edit",
    });
  });

  it("does not ask when the recipe suggests the mode already in use", async () => {
    mocks.sessionSnapshot.mockResolvedValue(session({}));
    render(panelWith({}));
    await screen.findByText("Edit custom guided task");
    await chooseOption(userEvent.setup(), guidedTask(), /^Inspect recipe/);
    fireEvent.click(
      screen.getByRole("button", { name: "Use in this conversation" }),
    );
    await waitFor(() => expect(mocks.startRecipe).toHaveBeenCalled());
    expect(mocks.confirmDialog).not.toHaveBeenCalled();
    expect(sentOverrides()).toEqual({ recipeId: "b" });
  });

  it.each([
    [
      "removes a mode the recipe set",
      { recipePriorMode: null, mode: "edit" },
      {},
    ],
    [
      "restores the mode from before the recipe",
      { recipePriorMode: "inspect", mode: "edit" },
      { mode: "inspect" },
    ],
    [
      "keeps a mode the user chose after the recipe",
      { recipePriorMode: null, mode: "inspect" },
      { mode: "inspect" },
    ],
  ])("Turn off guided task %s", async (_name, saved, expected) => {
    const overrides = {
      recipeId: "a",
      recipeSetMode: "edit",
      webSearch: true,
      ...saved,
    };
    mocks.sessionSnapshot.mockResolvedValue(session(overrides));
    render(panelWith(overrides));
    const disable = await screen.findByRole("button", {
      name: "Turn off guided task",
    });
    await waitFor(() => expect(disable).toBeEnabled());
    fireEvent.click(disable);
    await waitFor(() => expect(mocks.updateSession).toHaveBeenCalled());
    expect(sentOverrides()).toEqual({ webSearch: true, ...expected });
  });
});
