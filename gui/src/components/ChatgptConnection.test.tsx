import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { StrictMode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open as openUrl } from "@tauri-apps/plugin-shell";
import ChatgptConnection from "./ChatgptConnection";
import { confirmDialog } from "./DialogService";
const events = vi.hoisted(() => ({ changed: null as null | (() => void) }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("./DialogService", () => ({
  confirmDialog: vi.fn(),
  notify: vi.fn(),
}));
vi.mock("@tauri-apps/plugin-shell", () => ({
  open: vi.fn().mockResolvedValue(undefined),
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (_name, callback) => {
    events.changed = callback;
    return () => {};
  }),
}));
const mocked = vi.mocked(invoke);
let pending: { loginId: string; epoch: number } | null;
let signedIn: boolean;
let choices: Array<{ source: string; label: string; email: string }>;
let seen: string[];
let planOff: boolean;
let signInAgain: boolean;
let signInError: string | null;
beforeEach(() => {
  signInError = null;
  seen = ["welcome", "automations"];
  planOff = false;
  signInAgain = false;
  vi.mocked(openUrl).mockClear();
  vi.mocked(confirmDialog).mockReset();
  pending = null;
  signedIn = false;
  choices = [];
  mocked.mockReset();
  mocked.mockImplementation(async (command, args) => {
    if (command === "chatgpt_account_status")
      return {
        account: {
          status: planOff ? "unsupported" : signedIn ? "chatgpt" : "signedOut",
          email: signedIn ? "test@example.invalid" : null,
          unsupportedAccountType: planOff ? "plan_use_off" : null,
        },
        seen,
        signInAgain,
        signInError,
        epoch: 5,
        version: "0.153.4",
        loginInProgress: !!pending,
        pendingLogin: pending,
        existingAccounts: choices,
      };
    if (command === "chatgpt_login_start") {
      pending = { loginId: "login-1", epoch: 5 };
      return pending;
    }
    if (command === "chatgpt_login_cancel") {
      expect(args).toEqual(pending);
      pending = null;
      return true;
    }
    if (command === "chatgpt_logout") {
      signedIn = false;
      return;
    }
    if (command === "chatgpt_note_seen") {
      seen = [...seen, (args as { note: string }).note];
      return;
    }
    if (command === "chatgpt_select_existing_account") {
      signedIn = true;
      choices = [];
      return;
    }
    throw new Error(`Unexpected command ${command}`);
  });
});
it("uses one login and can cancel it after the panel is remounted", async () => {
  const view = render(<ChatgptConnection />);
  const login = await screen.findByRole("button", {
    name: "Continue with ChatGPT",
  });
  await waitFor(() => expect(login).toBeEnabled());
  fireEvent.click(login);
  await screen.findByRole("button", { name: "Cancel sign-in" });
  view.unmount();
  render(<ChatgptConnection />);
  fireEvent.click(
    await screen.findByRole("button", { name: "Cancel sign-in" }),
  );
  await waitFor(() =>
    expect(mocked).toHaveBeenCalledWith("chatgpt_login_cancel", {
      loginId: "login-1",
      epoch: 5,
    }),
  );
  expect(
    mocked.mock.calls.some(
      ([command]) =>
        command.startsWith("workflow_") || command.startsWith("workbench_"),
    ),
  ).toBe(false);
});
it("updates all account controls on the shared event and signs out globally", async () => {
  const onAccountChange = vi.fn();
  render(<ChatgptConnection onAccountChange={onAccountChange} />);
  await screen.findByText("Not signed in to ChatGPT.");
  signedIn = true;
  await act(async () => {
    events.changed?.();
  });
  expect(await screen.findByText("· test@example.invalid")).toBeInTheDocument();
  expect(screen.getByText("Signed in")).toBeVisible();
  expect(onAccountChange).toHaveBeenCalledTimes(1);
  fireEvent.click(screen.getByRole("button", { name: "More account actions" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Sign out" }));
  await screen.findByText("Not signed in to ChatGPT.");
  expect(mocked).toHaveBeenCalledWith("chatgpt_logout");
});
it("says why another sign-in failed while the account stays signed in", async () => {
  signedIn = true;
  signInError = "ChatGPT sign-in was cancelled in the browser.";
  render(<ChatgptConnection />);
  expect(await screen.findByRole("alert")).toHaveTextContent(signInError);
  expect(screen.getByText("Signed in")).toBeVisible();
});
it("offers saved accounts and another one from the menu", async () => {
  signedIn = true;
  choices = [
    {
      source: "oaiapp_2",
      label: "b@example.invalid",
      email: "b@example.invalid",
    },
  ];
  render(<ChatgptConnection />);
  await screen.findByText("· test@example.invalid");
  const more = screen.getByRole("button", { name: "More account actions" });
  fireEvent.click(more);
  fireEvent.click(
    await screen.findByRole("menuitem", { name: "Use b@example.invalid" }),
  );
  await waitFor(() =>
    expect(mocked).toHaveBeenCalledWith("chatgpt_select_existing_account", {
      source: "oaiapp_2",
    }),
  );
  await waitFor(() => expect(more).toBeEnabled());
  fireEvent.click(more);
  const another = await screen.findByRole("menuitem", {
    name: "Use another account",
  });
  await waitFor(() => expect(another).toBeEnabled());
  fireEvent.click(another);
  await waitFor(() =>
    expect(mocked).toHaveBeenCalledWith("chatgpt_login_start", {
      another: true,
    }),
  );
});

it("explains a sign-in from an earlier version and one without plan use", async () => {
  signInAgain = true;
  const view = render(<ChatgptConnection />);
  expect(
    await screen.findByText(/Sign in again to keep using it/),
  ).toBeVisible();
  view.unmount();
  signInAgain = false;
  planOff = true;
  render(<ChatgptConnection />);
  const turnOn = await screen.findByRole("button", {
    name: "Turn on plan use",
  });
  await waitFor(() => expect(turnOn).toBeEnabled());
  fireEvent.click(turnOn);
  await waitFor(() =>
    expect(mocked).toHaveBeenCalledWith("chatgpt_login_start", {
      another: false,
    }),
  );
});

it("confirms plan use once, with a way to manage it", async () => {
  signedIn = true;
  seen = [];
  vi.mocked(confirmDialog).mockResolvedValue(true);
  const view = render(<ChatgptConnection />);
  await waitFor(() =>
    expect(mocked).toHaveBeenCalledWith("chatgpt_note_seen", {
      note: "welcome",
    }),
  );
  expect(confirmDialog).toHaveBeenCalledWith(
    expect.stringContaining("your ChatGPT plan's limits"),
    expect.objectContaining({ confirmLabel: "Got it", acknowledgeOnly: true }),
  );
  expect(openUrl).not.toHaveBeenCalled();
  view.unmount();
  render(<ChatgptConnection />);
  await screen.findByText("· test@example.invalid");
  expect(confirmDialog).toHaveBeenCalledTimes(1);
  fireEvent.click(screen.getByRole("button", { name: "Manage usage" }));
  expect(openUrl).toHaveBeenCalledWith("https://chatgpt.com/settings/usage");
});

it("lets automations use the plan only once the person agrees", async () => {
  signedIn = true;
  seen = ["welcome"];
  render(<ChatgptConnection />);
  await screen.findByText("· test@example.invalid");
  const allow = async () => {
    fireEvent.click(
      screen.getByRole("button", { name: "More account actions" }),
    );
    const item = await screen.findByRole("menuitem", {
      name: "Allow automations",
    });
    await waitFor(() => expect(item).toBeEnabled());
    fireEvent.click(item);
  };
  const recorded = () =>
    mocked.mock.calls.filter(([command]) => command === "chatgpt_note_seen");
  vi.mocked(confirmDialog).mockResolvedValue(false);
  await allow();
  await waitFor(() => expect(confirmDialog).toHaveBeenCalledTimes(1));
  expect(recorded()).toHaveLength(0);
  vi.mocked(confirmDialog).mockResolvedValue(true);
  await waitFor(() => allow());
  await waitFor(() => expect(recorded()).toHaveLength(1));
  expect(recorded()[0][1]).toEqual({ note: "automations" });
});
it("shows the active-work explanation when account switching is blocked", async () => {
  const original = mocked.getMockImplementation()!;
  mocked.mockImplementation(async (command, args) => {
    if (command === "chatgpt_login_start")
      throw "Wait for active Conversations and Reviews to finish";
    return original(command, args);
  });
  render(<ChatgptConnection />);
  const login = await screen.findByRole("button", {
    name: "Continue with ChatGPT",
  });
  await waitFor(() => expect(login).toBeEnabled());
  fireEvent.click(login);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Wait for active Conversations and Reviews to finish",
  );
});

it("keeps a failed action's error through background polls until the next action", async () => {
  const original = mocked.getMockImplementation()!;
  mocked.mockImplementation((command, args) =>
    command === "chatgpt_login_start"
      ? Promise.reject("Browser sign-in could not start.")
      : original(command, args),
  );
  vi.useFakeTimers({ shouldAdvanceTime: true });
  try {
    render(<ChatgptConnection />);
    const login = await screen.findByRole("button", {
      name: "Continue with ChatGPT",
    });
    await waitFor(() => expect(login).toBeEnabled());
    fireEvent.click(login);
    await screen.findByText("Browser sign-in could not start.");
    await act(() => vi.advanceTimersByTimeAsync(10_000));
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Browser sign-in could not start.",
    );
    mocked.mockImplementation(original);
    fireEvent.click(
      screen.getByRole("button", { name: "More account actions" }),
    );
    fireEvent.click(await screen.findByRole("menuitem", { name: "Refresh" }));
    await waitFor(() =>
      expect(screen.queryByRole("alert")).not.toBeInTheDocument(),
    );
  } finally {
    vi.useRealTimers();
  }
});

it("ignores a status read that started before a sign-out and finished after it", async () => {
  signedIn = true;
  render(<ChatgptConnection />);
  await screen.findByText("· test@example.invalid");
  const original = mocked.getMockImplementation()!;
  let finishPoll: () => void = () => {};
  mocked.mockImplementationOnce(async (command, args) => {
    // This read sees the account before the sign-out but answers late.
    const before = await original(command, args);
    await new Promise<void>((resolve) => (finishPoll = resolve));
    return before;
  });
  await act(async () => {
    events.changed?.();
  });
  fireEvent.click(screen.getByRole("button", { name: "More account actions" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Sign out" }));
  await screen.findByText("Not signed in to ChatGPT.");
  await act(async () => finishPoll());
  expect(screen.getByText("Not signed in to ChatGPT.")).toBeInTheDocument();
});

it("removes every account listener after a StrictMode mount", async () => {
  const stops = [vi.fn(), vi.fn()];
  const ready: Array<() => void> = [];
  for (const stop of stops)
    vi.mocked(listen).mockImplementationOnce(
      () => new Promise((resolve) => ready.push(() => resolve(stop))),
    );
  const view = render(
    <StrictMode>
      <ChatgptConnection />
    </StrictMode>,
  );
  await screen.findByText("Not signed in to ChatGPT.");
  expect(ready).toHaveLength(2);
  await act(async () => ready.forEach((resolve) => resolve()));
  view.unmount();
  for (const stop of stops) expect(stop).toHaveBeenCalledTimes(1);
});

it("asks after a sign-in when a schedule already uses ChatGPT", async () => {
  seen = ["welcome"];
  signedIn = true;
  const base = mocked.getMockImplementation()!;
  let schedules = [{ enabled: false, scope: { connectionId: "codex" } }];
  mocked.mockImplementation(async (command, args) =>
    command === "task_schedules" ? schedules : base(command, args),
  );
  vi.mocked(confirmDialog).mockResolvedValue(true);
  const view = render(<ChatgptConnection />);
  await waitFor(() => expect(mocked).toHaveBeenCalledWith("task_schedules"));
  expect(confirmDialog).not.toHaveBeenCalled();
  view.unmount();

  schedules = [
    { enabled: true, scope: { connectionId: "claude" } },
    { enabled: true, scope: { connectionId: "codex" } },
  ];
  render(<ChatgptConnection />);
  await waitFor(() =>
    expect(mocked).toHaveBeenCalledWith("chatgpt_note_seen", {
      note: "automations",
    }),
  );
  expect(confirmDialog).toHaveBeenCalledOnce();
});
