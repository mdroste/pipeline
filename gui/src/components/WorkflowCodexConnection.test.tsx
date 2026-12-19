import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import WorkflowCodexConnection from "./WorkflowCodexConnection";

const listeners = vi.hoisted(() => new Map<string, () => void>());
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, callback: () => void) => {
    listeners.set(name, callback);
    return () => listeners.delete(name);
  }),
}));
const mocked = vi.mocked(invoke);
let unresolved: Array<{ id: string; state: string; label: string }> = [];
const statusReads = () =>
  mocked.mock.calls.filter(([command]) => command === "workflow_codex_status")
    .length;

afterEach(() => {
  vi.useRealTimers();
});

beforeEach(() => {
  unresolved = [];
  listeners.clear();
  mocked.mockReset();
  mocked.mockImplementation(async (command) => {
    if (command === "workflow_codex_status")
      return {
        account: { status: "signedOut", email: null, planType: null },
        version: "0.153.4",
        epoch: 9,
        loginInProgress: false,
        unresolvedAttempts: unresolved,
      };
    if (command === "workflow_codex_acknowledge_attempt") {
      unresolved = [];
      return null;
    }
    throw new Error(`Unexpected command ${command}`);
  });
});

describe("Workflow Codex connection", () => {
  it("requires an explicit action to abandon an unresolved attempt", async () => {
    unresolved = [
      { id: "a".repeat(32), state: "accepted", label: "Technical review" },
    ];
    render(<WorkflowCodexConnection />);
    const acknowledge = await screen.findByRole("button", {
      name: "Continue without it",
    });
    expect(mocked).not.toHaveBeenCalledWith(
      "workflow_codex_acknowledge_attempt",
      expect.anything(),
    );
    fireEvent.click(acknowledge);
    await waitFor(() =>
      expect(mocked).toHaveBeenCalledWith(
        "workflow_codex_acknowledge_attempt",
        { id: "a".repeat(32), epoch: 9 },
      ),
    );
  });

  it("acts on attempts read from disk with no runtime running", async () => {
    unresolved = [
      { id: "d".repeat(32), state: "accepted", label: "Technical review" },
    ];
    const status = mocked.getMockImplementation()!;
    mocked.mockImplementation(async (command, args) => {
      if (command === "workflow_codex_status")
        return { epoch: null, unresolvedAttempts: unresolved };
      if (command === "workflow_codex_reconcile_attempt")
        return {
          status: "inProgress",
          resolved: false,
          preview: "",
          recordPath: "/attempts/d.json",
        };
      return status(command, args);
    });
    render(<WorkflowCodexConnection />);
    fireEvent.click(
      await screen.findByRole("button", { name: "Check saved result" }),
    );
    await waitFor(() =>
      expect(mocked).toHaveBeenCalledWith("workflow_codex_reconcile_attempt", {
        id: "d".repeat(32),
        epoch: null,
      }),
    );
    expect(await screen.findByText(/still running/)).toBeVisible();
  });

  it("reads the status once instead of polling, and hides failed reads", async () => {
    vi.useFakeTimers();
    mocked.mockImplementation(async (command) => {
      if (command === "workflow_codex_status")
        throw new Error("Codex App Server could not start");
      throw new Error(`Unexpected command ${command}`);
    });
    const { container } = render(<WorkflowCodexConnection />);
    await act(async () => {});
    expect(statusReads()).toBe(1);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(30_000);
    });
    expect(statusReads()).toBe(1);
    expect(container).toBeEmptyDOMElement();
  });

  it("reads the status again when the ChatGPT account changes", async () => {
    render(<WorkflowCodexConnection />);
    await waitFor(() => expect(statusReads()).toBe(1));
    unresolved = [
      { id: "b".repeat(32), state: "accepted", label: "Technical review" },
    ];
    act(() => listeners.get("chatgpt:account-changed")?.());
    expect(
      await screen.findByRole("button", { name: "Continue without it" }),
    ).toBeVisible();
    expect(statusReads()).toBe(2);
  });

  it("keeps an action error until the next action", async () => {
    unresolved = [
      { id: "c".repeat(32), state: "accepted", label: "Technical review" },
    ];
    const status = mocked.getMockImplementation()!;
    mocked.mockImplementation(async (command, args) => {
      if (command === "workflow_codex_acknowledge_attempt")
        throw "Could not write the attempt record";
      return status(command, args);
    });
    render(<WorkflowCodexConnection />);
    fireEvent.click(
      await screen.findByRole("button", { name: "Continue without it" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not write the attempt record",
    );
    // A later status read (here from the account event) must not clear it.
    act(() => listeners.get("chatgpt:account-changed")?.());
    await waitFor(() => expect(statusReads()).toBe(2));
    await act(async () => {});
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Could not write the attempt record",
    );
  });
});

describe("Review recovery notice", () => {
  it("explains a stuck call in plain words and keeps the record path behind a button", async () => {
    unresolved = [
      { id: "e".repeat(32), state: "accepted", label: "Methods reviewer" },
    ];
    const status = mocked.getMockImplementation()!;
    mocked.mockImplementation(async (command, args) => {
      if (command === "workflow_codex_reconcile_attempt")
        return {
          status: "completed",
          resolved: true,
          preview: "Two concerns about identification.",
          recordPath: "/attempts/e.json",
        };
      return status(command, args);
    });
    render(<WorkflowCodexConnection />);
    expect(
      await screen.findByText("A review call needs your attention"),
    ).toBeVisible();
    expect(
      screen.getByText(/sent, but its result wasn’t confirmed/),
    ).toBeVisible();
    expect(screen.queryByText(/eeeeeeee/)).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Check saved result" }));
    expect(
      await screen.findByText("The call finished. New review calls can run."),
    ).toBeVisible();
    expect(screen.queryByText("/attempts/e.json")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Show saved record" }));
    expect(screen.getByText("/attempts/e.json")).toBeVisible();
    // The record opens in its folder by the attempt's identity, never by path.
    fireEvent.click(screen.getByRole("button", { name: /^Show in / }));
    await waitFor(() =>
      expect(mocked).toHaveBeenCalledWith("workflow_codex_reveal_attempt", {
        id: "e".repeat(32),
      }),
    );
  });
});
