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
import ChatgptConnection from "./ChatgptConnection";
const events = vi.hoisted(() => ({ changed: null as null | (() => void) }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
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
beforeEach(() => {
  pending = null;
  signedIn = false;
  choices = [];
  mocked.mockReset();
  mocked.mockImplementation(async (command, args) => {
    if (command === "chatgpt_account_status")
      return {
        account: {
          status: signedIn ? "chatgpt" : "signedOut",
          email: signedIn ? "test@example.invalid" : null,
        },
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
    name: "Sign in to ChatGPT",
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
it("lets the user choose between conflicting saved accounts", async () => {
  choices = [
    { source: "workspace", label: "Conversations", email: "a@example.invalid" },
    { source: "reviews", label: "Reviews", email: "b@example.invalid" },
  ];
  render(<ChatgptConnection />);
  fireEvent.click(
    await screen.findByRole("button", {
      name: "Use Reviews account (b@example.invalid)",
    }),
  );
  await waitFor(() =>
    expect(mocked).toHaveBeenCalledWith("chatgpt_select_existing_account", {
      source: "reviews",
    }),
  );
  await screen.findByText("· test@example.invalid");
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
    name: "Sign in to ChatGPT",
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
      name: "Sign in to ChatGPT",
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

it("shows usage as quiet fact rows and names a window with no length", async () => {
  signedIn = true;
  const original = mocked.getMockImplementation()!;
  mocked.mockImplementation(async (command, args) => {
    if (command === "chatgpt_model_catalog")
      return { models: [], defaultModel: null };
    if (command === "chatgpt_rate_limits")
      return {
        source: "perBucket",
        buckets: [
          {
            limitId: "codex",
            limitName: "Codex",
            planType: "plus",
            primary: {
              usedPercent: 38,
              remainingPercent: 62,
              windowDurationMins: 300,
              resetsAt: null,
            },
            secondary: {
              usedPercent: 10,
              remainingPercent: 90,
              windowDurationMins: null,
              resetsAt: null,
            },
          },
        ],
      };
    return original(command, args);
  });
  render(<ChatgptConnection />);
  const details = await screen.findByRole("button", { name: "Models & usage" });
  await waitFor(() => expect(details).toBeEnabled());
  fireEvent.click(details);
  expect(
    await screen.findByText(
      "5-hour limit · 62% left; Longer-term limit · 90% left",
    ),
  ).toBeVisible();
  expect(screen.queryByText(/Second limit/)).toBeNull();
});
