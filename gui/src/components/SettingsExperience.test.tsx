import { beforeEach, expect, it, vi } from "vitest";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import SettingsPage from "./SettingsPage";
import ConnectionStatus from "./settings/ConnectionStatus";
import { makeSettings, catalog } from "../test/settingsFixtures";
import { PREFERENCES_KEY, readAppPreferences } from "../lib/appPreferences";
import { onGetStartedRequest } from "../lib/getStarted";
import { chooseOption, selectValue } from "../test/selectHelpers";
const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  confirm: vi.fn(),
  requestDesktopNotifications: vi.fn(),
  playNotificationSound: vi.fn(),
  deliverNotice: vi.fn(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
}));
vi.mock("./DialogService", () => ({ confirmDialog: mocks.confirm }));
vi.mock("../lib/appNotifications", () => mocks);
beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
  mocks.confirm.mockResolvedValue(false);
  mocks.invoke.mockImplementation(
    async (command: string, args?: { provider?: string }) => {
      if (command === "get_settings")
        return { settings: makeSettings(), warnings: [] };
      if (command === "get_model_catalog")
        return catalog(args?.provider ?? "claude", "api", "test");
      if (command === "list_engines") return [];
      if (command === "get_storage_settings")
        return {
          activeDirectory: "/data",
          configuredDirectory: "/data",
          defaultDirectory: "/data",
          restartRequired: false,
          error: null,
        };
      if (command === "runs_disk_usage") return { count: 2, bytes: 1000 };
      if (command === "workflow_codex_status")
        return {
          account: { status: "signedOut" },
          version: "test",
          epoch: 1,
          loginInProgress: false,
        };
      if (command === "workbench_codex_account_state")
        return { status: "signedOut" };
      if (command === "workbench_get_title_preferences")
        return { enabled: true, model: null, effort: null };
      return undefined;
    },
  );
});
const view = (props = {}) =>
  render(
    <SettingsPage
      onClose={() => {}}
      theme="system"
      onThemeChange={() => {}}
      {...props}
    />,
  );
it("opens General with ten categories and persists appearance, editor, startup, and send preferences", async () => {
  const user = userEvent.setup();
  view();
  expect(await screen.findByRole("heading", { name: "General" })).toBeVisible();
  expect(
    within(
      screen.getByRole("navigation", { name: "Settings categories" }),
    ).getAllByRole("button"),
  ).toHaveLength(10);
  await chooseOption(
    user,
    screen.getByRole("combobox", { name: "Interface text size" }),
    "125%",
  );
  await chooseOption(
    user,
    screen.getByRole("combobox", { name: "Editor font size" }),
    "18 px",
  );
  await user.click(screen.getByRole("switch", { name: "Wrap long lines" }));
  await chooseOption(
    user,
    screen.getByRole("combobox", { name: "When Pipeline opens" }),
    "Show Home overview",
  );
  await user.click(screen.getByRole("button", { name: "Conversations" }));
  const bubbles = screen.getByRole("switch", { name: "Show answer bubbles" });
  expect(bubbles).toBeChecked();
  await user.click(bubbles);
  await chooseOption(
    user,
    screen.getByRole("combobox", { name: "Send message with" }),
    /\+Enter$/,
  );
  expect(readAppPreferences()).toMatchObject({
    interfaceScale: 125,
    editorFontSize: 18,
    editorWrap: true,
    startup: "home",
    sendShortcut: "mod-enter",
    answerBubbles: false,
  });
  expect(JSON.parse(localStorage.getItem(PREFERENCES_KEY)!)).toMatchObject({
    startup: "home",
    answerBubbles: false,
  });
  expect(
    mocks.invoke.mock.calls.some(([name]) => name === "save_settings"),
  ).toBe(false);
});
it("opens the setup guide and the Welcome card from Startup", async () => {
  const user = userEvent.setup();
  const opened = vi.fn();
  const stop = onGetStartedRequest(opened);
  // Links made while the Welcome card was under Advanced still reach it.
  view({ initialSection: "advanced", targetId: "welcome-card" });
  const again = await screen.findByRole("button", { name: "Show again" });
  await waitFor(() => expect(again).toHaveFocus());
  await user.click(again);
  expect(opened).toHaveBeenCalledWith("welcome");
  await user.click(screen.getByRole("button", { name: "Open" }));
  expect(opened).toHaveBeenCalledWith("setup");
  stop();
});
it("finds synonyms, shows current values, and opens an advanced parser control", async () => {
  const user = userEvent.setup();
  view();
  const search = await screen.findByRole("searchbox");
  await user.type(search, "OCR formula");
  await user.click(
    screen.getByRole("button", { name: /Keep equation numbers/ }),
  );
  const toggle = await screen.findByRole("switch", {
    name: "Keep equation numbers",
  });
  await waitFor(() => expect(toggle).toHaveFocus());
  expect(toggle.closest("details")).toHaveAttribute("open");
});
it.each([
  ["Reports to keep", "Maximum saved reports"],
  ["Size limit (GB)", "Review history size limit in GB"],
])("opens %s from search and from its earlier name", async (label, target) => {
  const user = userEvent.setup();
  const { unmount } = view();
  await user.type(await screen.findByRole("searchbox"), label);
  await user.click(
    screen.getByRole("button", { name: (name) => name.startsWith(label) }),
  );
  const found = await screen.findByLabelText(label);
  await waitFor(() => expect(found).toHaveFocus());
  unmount();
  view({ initialSection: "storage", targetId: target });
  const linked = await screen.findByLabelText(label);
  await waitFor(() => expect(linked).toHaveFocus());
});
it("leaves partial keys private during search and asks before discarding a credential draft", async () => {
  const user = userEvent.setup();
  view({ initialSection: "providers" });
  const key = await screen.findByLabelText("Local API key");
  await user.type(key, "private-key");
  await user.type(screen.getByRole("searchbox"), "startup");
  expect(screen.queryByText(/private-key/)).not.toBeInTheDocument();
  await user.clear(screen.getByRole("searchbox"));
  expect(key).toHaveValue("private-key");
  await user.click(screen.getByRole("button", { name: "General" }));
  expect(mocks.confirm).toHaveBeenCalled();
  expect(key).toBeVisible();
  expect(
    mocks.invoke.mock.calls.some(([name]) => name === "save_settings"),
  ).toBe(false);
  await user.click(screen.getByRole("button", { name: "Save Local API key" }));
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("save_settings", {
      expectedLocalBaseUrl: "http://localhost:11434/v1",
      settings: { local_api_key: "private-key" },
    }),
  );
});
it("does not persist an empty retention field and only commits valid input", async () => {
  const user = userEvent.setup();
  view({ initialSection: "workflow" });
  // The section re-renders as its storage details load; edit once they have.
  await screen.findByText(/2 reports/);
  const input = screen.getByLabelText("Size limit (GB)");
  await waitFor(() => expect(input).toHaveValue(5));
  await user.clear(input);
  await user.tab();
  await waitFor(() => expect(input).toHaveAttribute("aria-invalid", "true"));
  expect(
    mocks.invoke.mock.calls.some(([name]) => name === "save_settings"),
  ).toBe(false);
  await user.type(input, "12.5");
  await user.tab();
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("save_settings", {
      settings: expect.objectContaining({
        max_saved_run_bytes: 12_500_000_000,
      }),
    }),
  );
  const card = input.closest(".settings-card") as HTMLElement;
  await waitFor(() => expect(within(card).getByText("Saved")).toBeVisible());
});
it("shows why a connection check failed without an error prefix", async () => {
  const user = userEvent.setup();
  mocks.invoke.mockResolvedValue({
    readiness: {
      deps: [
        { name: "Claude CLI", found: false, hint: "Install Claude Code." },
      ],
    },
  });
  render(
    <ConnectionStatus
      provider="claude"
      settings={makeSettings()}
      onCheck={vi.fn()}
    />,
  );
  await user.click(screen.getByRole("button", { name: "Check connection" }));
  expect(await screen.findByText(/Install Claude Code\./)).toBeVisible();
  expect(screen.queryByText(/Error:/)).not.toBeInTheDocument();
});
it("shows on the Anthropic card when the Claude sign-in is about to end", () => {
  const card = (
    days: number,
    mode: "subscription" | "api" = "subscription",
  ) => (
    <ConnectionStatus
      provider="claude"
      settings={{ ...makeSettings(), claude_access_mode: mode }}
      onCheck={vi.fn()}
      dependencies={{
        ready: true,
        deps: [
          {
            name: "Claude CLI",
            found: true,
            version: "2.1.354",
            path: "",
            required: true,
            hint: "",
            cli_auth_status: "signed_in",
            sign_in_ends: new Date(Date.now() + days * 864e5).toISOString(),
          },
        ],
      }}
    />
  );
  const { rerender } = render(card(60));
  expect(screen.queryByText(/Your Claude sign-in/)).toBeNull();
  rerender(card(4));
  expect(screen.getByText(/Your Claude sign-in ends on/)).toBeVisible();
  expect(screen.getByText("claude auth login")).toBeVisible();
  // An API key does not use that sign-in.
  rerender(card(4, "api"));
  expect(screen.queryByText(/Your Claude sign-in/)).toBeNull();
});
it("discards an old sign-in check when the connection changes", async () => {
  const user = userEvent.setup();
  let finish!: (value: unknown) => void;
  mocks.invoke.mockImplementation(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  const onCheck = vi.fn().mockResolvedValue(undefined);
  const settings = makeSettings();
  const { rerender } = render(
    <ConnectionStatus
      provider="claude"
      settings={settings}
      onCheck={onCheck}
    />,
  );
  await user.click(screen.getByRole("button", { name: "Check connection" }));
  rerender(
    <ConnectionStatus
      provider="claude"
      settings={{ ...settings, claude_access_mode: "api" }}
      onCheck={onCheck}
    />,
  );
  await act(async () =>
    finish({
      readiness: {
        deps: [
          { name: "Claude CLI", found: true, cli_auth_status: "signed_in" },
        ],
      },
    }),
  );
  expect(screen.getByText("API key needed")).toBeVisible();
  expect(screen.queryByText("Connected")).not.toBeInTheDocument();
  expect(onCheck).not.toHaveBeenCalled();
  expect(
    screen.getByRole("button", { name: "Check connection" }),
  ).toBeEnabled();
});
it("keeps the desktop setting off when permission is denied", async () => {
  const user = userEvent.setup();
  mocks.requestDesktopNotifications.mockResolvedValue(false);
  view({ initialSection: "notifications" });
  await user.click(
    await screen.findByRole("switch", { name: "Desktop notifications" }),
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "blocked by your system",
  );
  expect(readAppPreferences().desktopNotifications).toBe(false);
  mocks.requestDesktopNotifications.mockResolvedValue(true);
  await user.click(
    screen.getByRole("switch", { name: "Desktop notifications" }),
  );
  await waitFor(() =>
    expect(readAppPreferences().desktopNotifications).toBe(true),
  );
});
it("reports local preference write failures without applying the change", async () => {
  const user = userEvent.setup();
  view();
  const select = await screen.findByRole("combobox", {
    name: "Interface text size",
  });
  const setItem = localStorage.setItem.bind(localStorage);
  const write = vi
    .spyOn(localStorage, "setItem")
    .mockImplementation((key, value) => {
      // Inject the preference failure without failing unrelated panel-width effects.
      if (key === PREFERENCES_KEY) throw new Error("full");
      setItem(key, value);
    });
  await chooseOption(user, select, "125%");
  expect(screen.getByRole("alert")).toHaveTextContent(
    "Couldn’t save this preference",
  );
  expect(selectValue(select)).toBe("100");
  write.mockRestore();
});

it("reports an unacknowledged API key change in the credential row and retries it", async () => {
  const standard = mocks.invoke.getMockImplementation()!;
  let fail = true;
  mocks.invoke.mockImplementation(async (name, args) => {
    if (name === "save_settings" && fail) throw new Error("disk full");
    return standard(name, args);
  });
  const user = userEvent.setup();
  view({ initialSection: "providers" });
  await user.type(await screen.findByLabelText("Local API key"), "fixture-key");
  await user.click(screen.getByRole("button", { name: "Save Local API key" }));
  expect(
    await screen.findByText("API key change could not be saved"),
  ).toBeVisible();
  expect(screen.queryByText("API key saved")).toBeNull();
  fail = false;
  await user.click(screen.getByRole("button", { name: "Retry key change" }));
  expect(await screen.findByText("API key saved")).toBeVisible();
});
