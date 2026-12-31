import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import {
  CLAUDE_PLAN_STATEMENT,
  claudePlanAnswer,
} from "../../lib/claudePlanNotice";
import {
  openGetStarted,
  readGetStarted,
  saveGetStarted,
} from "../../lib/getStarted";
import type { DepStatus, DepsReport, Settings } from "../../lib/settingsTypes";
import { makeSettings } from "../../test/settingsFixtures";
import GetStartedHost from "./GetStartedHost";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: () => Promise.resolve(() => {}),
}));

const claude = (overrides: Partial<DepStatus> = {}): DepStatus => ({
  name: "Claude CLI",
  found: true,
  version: "1.0.0",
  path: "/usr/local/bin/claude",
  required: false,
  hint: "",
  cli_auth_status: "signed_in",
  ...overrides,
});

const waiting: DepsReport = {
  ready: false,
  deps: [claude({ plan_notice_needed: true, plan_waits_for_notice: true })],
};

// Settings as the native side holds them: a save changes what the next read
// returns.
let stored: Settings;
let failSave = false;
let failLoad = false;

function respond(command: string, args?: { settings?: Partial<Settings> }) {
  switch (command) {
    case "chatgpt_account_status":
      return Promise.resolve({
        account: {
          status: "none",
          email: null,
          planType: null,
          unsupportedAccountType: null,
          requiresOpenaiAuth: true,
        },
        epoch: 1,
        version: "0.165.0",
        loginInProgress: false,
      });
    case "get_settings":
      if (failLoad) return Promise.reject(new Error("The file is busy."));
      return Promise.resolve({ settings: stored, warnings: [] });
    case "save_settings":
      if (failSave) return Promise.reject(new Error("The disk is full."));
      stored = { ...stored, ...args?.settings };
      return Promise.resolve();
    default:
      return Promise.reject(new Error(`unexpected ${command}`));
  }
}

function renderHost(dependencies: DepsReport | null = waiting) {
  const onCheckDependencies = vi.fn();
  const view = render(
    <GetStartedHost
      dependencies={dependencies}
      dependenciesLoading={false}
      onCheckDependencies={onCheckDependencies}
      onNewReview={vi.fn()}
      onNewProject={vi.fn()}
    />,
  );
  return { onCheckDependencies, ...view };
}

// Lazy chunks: load them once so a busy machine doesn't outlast a findBy wait.
beforeAll(async () => {
  await Promise.all([
    import("./Welcome"),
    import("./GetStartedSheet"),
    import("../ClaudePlanDialog"),
  ]);
}, 30_000);

beforeEach(() => {
  localStorage.clear();
  stored = { ...makeSettings(), ...claudePlanAnswer(false) };
  failSave = false;
  failLoad = false;
  invoke.mockReset().mockImplementation(respond);
});

const welcome = () =>
  screen.findByRole("dialog", { name: "Welcome to Pipeline" });
const guide = () =>
  screen.findByRole("dialog", { name: "Get started with Pipeline" });
const notice = () =>
  screen.findByRole("dialog", {
    name: "Before Pipeline uses your Claude plan",
  });
const saves = () =>
  invoke.mock.calls.filter(([command]) => command === "save_settings");

describe("Welcome card", () => {
  it("opens first on a first launch and says what each provider allows", async () => {
    renderHost();
    const card = await welcome();
    const rows = within(card)
      .getAllByRole("row")
      .map((row) =>
        [...row.querySelectorAll("th, td")].map((cell) => cell.textContent),
      );
    expect(rows).toEqual([
      ["Provider", "Your plan", "API key"],
      ["ChatGPT", "Allowed", "Allowed"],
      ["Claude", "Likely allowed", "Allowed"],
      ["Gemini", "Not allowed", "Allowed"],
    ]);
    // Nothing is confirmed for the researcher.
    const box = within(card).getByRole("checkbox", {
      name: CLAUDE_PLAN_STATEMENT,
    });
    await waitFor(() => expect(box).toBeEnabled());
    expect(box).not.toBeChecked();
    await waitFor(() =>
      expect(
        within(card).getByRole("button", { name: "Get started" }),
      ).toHaveFocus(),
    );
    expect(saves()).toEqual([]);
  });

  it("saves the confirmation when it is ticked and withdraws it when cleared", async () => {
    const user = userEvent.setup();
    const { onCheckDependencies } = renderHost();
    const card = await welcome();
    const box = within(card).getByRole("checkbox", {
      name: CLAUDE_PLAN_STATEMENT,
    });
    await waitFor(() => expect(box).toBeEnabled());
    await user.click(box);
    await waitFor(() => expect(box).toBeChecked());
    await waitFor(() => expect(box).toBeEnabled());
    expect(saves()).toEqual([
      ["save_settings", { settings: { claude_plan_notice: 1 } }],
    ]);
    // Readiness is read again, so the rest of the app sees the plan.
    expect(onCheckDependencies).toHaveBeenCalledOnce();

    await user.click(box);
    await waitFor(() => expect(box).not.toBeChecked());
    expect(saves()[1]).toEqual([
      "save_settings",
      { settings: { claude_plan_notice: 0 } },
    ]);
  });

  it("leaves the box clear and says so when the answer could not be saved", async () => {
    const user = userEvent.setup();
    failSave = true;
    const { onCheckDependencies } = renderHost();
    const card = await welcome();
    const box = within(card).getByRole("checkbox", {
      name: CLAUDE_PLAN_STATEMENT,
    });
    await waitFor(() => expect(box).toBeEnabled());
    await user.click(box);
    expect(await within(card).findByRole("alert")).toHaveTextContent(
      "Couldn’t save your answer. The disk is full.",
    );
    expect(box).not.toBeChecked();
    expect(box).toBeEnabled();
    expect(onCheckDependencies).not.toHaveBeenCalled();
  });

  it("keeps a saved answer when the settings can’t be read again", async () => {
    const user = userEvent.setup();
    const { onCheckDependencies } = renderHost();
    const card = await welcome();
    const box = within(card).getByRole("checkbox", {
      name: CLAUDE_PLAN_STATEMENT,
    });
    await waitFor(() => expect(box).toBeEnabled());
    failLoad = true;
    await user.click(box);
    await waitFor(() => expect(box).toBeEnabled());
    expect(stored.claude_plan_notice).toBe(1);
    expect(box).toBeChecked();
    expect(within(card).queryByRole("alert")).toBeNull();
    expect(onCheckDependencies).toHaveBeenCalledOnce();
  });

  it("continues to the guide without an answer and does not come back", async () => {
    const user = userEvent.setup();
    const { unmount } = renderHost();
    await user.click(
      within(await welcome()).getByRole("button", { name: "Get started" }),
    );
    const dialog = await guide();
    // The plan the researcher did not confirm waits in the guide.
    const row = within(dialog)
      .getByText("Claude", { selector: "p" })
      .closest("li")!;
    expect(await within(row).findByText("Confirmation needed")).toBeVisible();
    expect(readGetStarted()).toMatchObject({
      welcomed: true,
      offered: true,
      planNoticeOffered: true,
      dismissedAt: null,
    });
    expect(saves()).toEqual([]);
    unmount();

    // Quitting here reopens the guide, not the card or the notice by itself.
    renderHost();
    expect(await guide()).toBeVisible();
    expect(
      screen.queryByRole("dialog", { name: "Welcome to Pipeline" }),
    ).toBeNull();
  });

  it("closes like the guide and reopens from Settings with the saved answer", async () => {
    const user = userEvent.setup();
    const { unmount } = renderHost();
    await welcome();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(readGetStarted()).toMatchObject({
      welcomed: true,
      dismissedAt: expect.any(String),
    });
    unmount();

    stored = { ...stored, ...claudePlanAnswer(true) };
    renderHost();
    await act(async () => {});
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    act(() => openGetStarted("welcome"));
    const box = within(await welcome()).getByRole("checkbox", {
      name: CLAUDE_PLAN_STATEMENT,
    });
    await waitFor(() => expect(box).toBeChecked());
  });
});

describe("Claude plan notice in the guide", () => {
  it("confirms the notice from the Claude row", async () => {
    const user = userEvent.setup();
    saveGetStarted({ welcomed: true });
    const { onCheckDependencies } = renderHost();
    const dialog = await guide();
    const row = within(dialog)
      .getByText("Claude", { selector: "p" })
      .closest("li")!;
    await user.click(
      await within(row).findByRole("button", { name: "Review notice" }),
    );
    const prompt = await notice();
    // The safe answer has the focus.
    expect(
      within(prompt).getByRole("button", { name: "Not now" }),
    ).toHaveFocus();
    await user.click(
      within(prompt).getByRole("button", { name: "I understand" }),
    );
    expect(await within(row).findByText("Connected")).toBeVisible();
    expect(
      screen.queryByRole("dialog", {
        name: "Before Pipeline uses your Claude plan",
      }),
    ).toBeNull();
    expect(saves()).toEqual([
      ["save_settings", { settings: { claude_plan_notice: 1 } }],
    ]);
    expect(onCheckDependencies).toHaveBeenCalled();
  });

  it("does not ask again while readiness is being read", async () => {
    const user = userEvent.setup();
    // Someone who used Pipeline before reopens the guide from Home.
    localStorage.setItem("pipeline.ui.route", "#/home");
    const { rerender, onCheckDependencies } = renderHost({
      ready: false,
      deps: [],
    });
    act(() => openGetStarted("setup"));
    const host = (dependencies: DepsReport) => (
      <GetStartedHost
        dependencies={dependencies}
        dependenciesLoading={false}
        onCheckDependencies={onCheckDependencies}
        onNewReview={vi.fn()}
        onNewProject={vi.fn()}
      />
    );
    rerender(host(waiting));
    const dialog = await guide();
    await user.click(
      await within(dialog).findByRole("button", { name: "Review notice" }),
    );
    await user.click(
      within(await notice()).getByRole("button", { name: "I understand" }),
    );
    await within(dialog).findByText("Connected");
    // Closed before the check that the answer started has come back.
    await user.click(within(dialog).getByRole("button", { name: /^Close/ }));
    await waitFor(() => expect(dialog).not.toBeInTheDocument());
    // The notice opens a moment later when it does, so wait for it in vain.
    await expect(
      screen.findByRole("dialog", undefined, { timeout: 300 }),
    ).rejects.toThrow();
  });
});

describe("Claude plan notice after an update", () => {
  // Interface state from an earlier version: no first-launch card.
  beforeEach(() => localStorage.setItem("pipeline.ui.route", "#/home"));

  it("asks someone already signed in to a Claude plan, once", async () => {
    const user = userEvent.setup();
    const { unmount } = renderHost();
    const prompt = await notice();
    await user.click(within(prompt).getByRole("button", { name: "Not now" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(saves()).toEqual([]);
    expect(readGetStarted()).toMatchObject({ planNoticeOffered: true });
    expect(readGetStarted()?.dismissedAt ?? null).toBeNull();
    unmount();

    renderHost();
    await act(async () => {});
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it.each([
    ["an API key", claude({ authenticated: true, version: "direct API" })],
    ["Console billing", claude({ authenticated: true })],
  ])("asks when reviews are ready on %s", async (_, dep) => {
    renderHost({
      ready: true,
      deps: [{ ...dep, plan_waits_for_notice: true }],
    });
    expect(await notice()).toBeVisible();
  });

  it("saves the confirmation and reads readiness again", async () => {
    const user = userEvent.setup();
    const { onCheckDependencies } = renderHost();
    await user.click(
      within(await notice()).getByRole("button", { name: "I understand" }),
    );
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    expect(saves()).toEqual([
      ["save_settings", { settings: { claude_plan_notice: 1 } }],
    ]);
    expect(onCheckDependencies).toHaveBeenCalledOnce();
  });

  it("keeps the notice open when the answer could not be saved", async () => {
    const user = userEvent.setup();
    failSave = true;
    const { onCheckDependencies } = renderHost();
    const prompt = await notice();
    await user.click(
      within(prompt).getByRole("button", { name: "I understand" }),
    );
    expect(await within(prompt).findByRole("alert")).toHaveTextContent(
      "Couldn’t save your answer. The disk is full.",
    );
    expect(onCheckDependencies).not.toHaveBeenCalled();
  });

  it.each([
    [
      "is signed out of Claude",
      claude({ cli_auth_status: "signed_out", plan_notice_needed: true }),
    ],
    ["has confirmed it or pays through the Console", claude()],
  ])("asks nobody who %s", async (_, dep) => {
    renderHost({ ready: false, deps: [dep] });
    await act(async () => {});
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    // Still unasked, so signing in to a plan later brings the notice.
    expect(readGetStarted()?.planNoticeOffered).toBeUndefined();
  });
});
