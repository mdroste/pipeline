import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import ConversationTitleSettings from "./settings/ConversationTitleSettings";
import {
  chooseOption,
  selectOptionLabels,
  selectValue,
} from "../test/selectHelpers";

const mocks = vi.hoisted(() => ({
  accountState: vi.fn(),
  modelCatalog: vi.fn(),
  titlePreferences: vi.fn(),
  saveTitlePreferences: vi.fn(),
}));
vi.mock("../lib/workbench/conversationClient", () => ({
  conversationClient: mocks,
}));
vi.mock("../lib/workbench/runtimeClient", () => ({ runtimeClient: mocks }));

const model = (id: string, isDefault: boolean, efforts: string[]) => ({
  id,
  model: id,
  displayName: id,
  description: "",
  isDefault,
  defaultReasoningEffort: efforts[0],
  supportedReasoningEfforts: efforts.map((reasoningEffort) => ({
    reasoningEffort,
    description: "",
  })),
});

beforeEach(() => {
  vi.clearAllMocks();
  mocks.accountState.mockResolvedValue({
    status: "chatgpt",
    email: "r@example.test",
    planType: "plus",
  });
  mocks.modelCatalog.mockResolvedValue({
    models: [
      model("gpt-large", true, ["medium", "high"]),
      model("gpt-mini", false, ["low", "medium"]),
    ],
  });
  mocks.titlePreferences.mockResolvedValue({
    enabled: true,
    model: null,
    effort: null,
  });
  mocks.saveTitlePreferences.mockImplementation(
    async (preferences) => preferences,
  );
});

it("edits automatic title preferences and saves each change", async () => {
  const user = userEvent.setup();
  render(<ConversationTitleSettings />);
  const toggle = await screen.findByLabelText(
    "Name new conversations automatically",
  );
  expect(toggle).toBeChecked();
  const modelSelect = await screen.findByRole("combobox", {
    name: "Title model",
  });
  await waitFor(async () =>
    expect(await selectOptionLabels(user, modelSelect)).toContain("gpt-mini"),
  );
  const effortSelect = screen.getByRole("combobox", {
    name: "Title thinking level",
  });
  expect(await selectOptionLabels(user, effortSelect)).toContain("low");
  await chooseOption(user, modelSelect, "gpt-large");
  await waitFor(() =>
    expect(mocks.saveTitlePreferences).toHaveBeenLastCalledWith({
      enabled: true,
      model: "gpt-large",
      effort: null,
    }),
  );
  expect(await selectOptionLabels(user, effortSelect)).not.toContain("low");
  await chooseOption(user, effortSelect, "high");
  await waitFor(() =>
    expect(mocks.saveTitlePreferences).toHaveBeenLastCalledWith({
      enabled: true,
      model: "gpt-large",
      effort: "high",
    }),
  );
  await user.click(toggle);
  await waitFor(() =>
    expect(mocks.saveTitlePreferences).toHaveBeenLastCalledWith({
      enabled: false,
      model: "gpt-large",
      effort: "high",
    }),
  );
  expect(screen.getByRole("combobox", { name: "Title model" })).toBeDisabled();
});

it("keeps title settings editable while signed out", async () => {
  const user = userEvent.setup();
  mocks.accountState.mockResolvedValue({ status: "signedOut" });
  mocks.titlePreferences.mockResolvedValue({
    enabled: true,
    model: "gpt-mini",
    effort: "low",
  });
  render(<ConversationTitleSettings />);
  const modelSelect = await screen.findByRole("combobox", {
    name: "Title model",
  });
  expect(selectValue(modelSelect)).toBe("gpt-mini");
  expect(await selectOptionLabels(user, modelSelect)).toContain(
    "gpt-mini (saved, not available)",
  );
  expect(
    selectValue(screen.getByRole("combobox", { name: "Title thinking level" })),
  ).toBe("low");
  expect(
    screen.getByText("Sign in to ChatGPT to choose a model."),
  ).toBeInTheDocument();
});
