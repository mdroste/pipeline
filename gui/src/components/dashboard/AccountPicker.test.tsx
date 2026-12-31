import { afterEach, expect, it, vi } from "vitest";
import {
  cleanup,
  render,
  screen,
  fireEvent,
  act,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { ConnectionSettings } from "./Sources";
import DialogService from "../DialogService";
import { standInForDialogs } from "../../test/dialogElement";
import { googleEvents } from "./googleEvents";
const invoke = vi.hoisted(() => vi.fn());
const open = vi.hoisted(() => vi.fn(async (_url: string) => {}));
vi.mock("@tauri-apps/api/core", () => ({ invoke, Channel: class {} }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {} }));
vi.mock("@tauri-apps/plugin-shell", () => ({ open }));
standInForDialogs();
afterEach(cleanup);

it("keeps a private repository credential out of save, refresh, rendered settings and local storage", async () => {
  const user = userEvent.setup();
  const token = "github_pat_example";
  const click = (name: string) =>
    user.click(screen.getByRole("button", { name }));
  let id = "";
  invoke.mockImplementation(async (cmd, args) => {
    if (cmd === "workbench_project_index" || cmd === "dashboard_cancel_sign_in")
      return [];
    if (cmd === "dashboard_sign_in") {
      expect(args.login).toEqual({ method: "token", token });
      id = args.attempt;
      return {
        account: "@reader",
        resources: [{ name: "team/project", private: true }],
      };
    }
    if (cmd === "dashboard_feed") return '{"rows":[],"more":false}';
    if (cmd === "dashboard_connections") {
      if (args.change.action !== "save") return [];
      return [
        {
          id: "private",
          provider: "GitHub",
          label: "team/project",
          private: true,
          account: "@reader",
          resource: "team/project",
          projectId: "all",
          minutes: 15,
          remember: true,
          projects: {},
        },
      ];
    }
    throw Error(cmd);
  });
  render(
    <DialogService>
      <ConnectionSettings />
    </DialogService>,
  );
  await user.click(
    await screen.findByRole("combobox", { name: "Connection method" }),
  );
  await user.click(screen.getByRole("option", { name: "GitHub" }));
  await click("Use a fine-grained token");
  fireEvent.change(screen.getByLabelText("Fine-grained token"), {
    target: { value: token },
  });
  await click("Load repositories");
  expect(screen.getByRole("button", { name: "Connect" })).toBeDisabled();
  await user.click(screen.getByRole("combobox", { name: "Repository" }));
  await user.click(screen.getByRole("option", { name: /team\/project/ }));
  await click("Connect");
  expect(invoke).toHaveBeenCalledWith("dashboard_connections", {
    change: expect.objectContaining({
      action: "save",
      selection: { login: id, index: 0 },
      remember: true,
    }),
  });
  expect(invoke).toHaveBeenCalledWith("dashboard_feed", { id: "private" });
  expect(await screen.findByText(/@reader/)).toBeVisible();
  expect(document.body.innerHTML + JSON.stringify(localStorage)).not.toContain(
    token,
  );
  expect(
    JSON.stringify(
      invoke.mock.calls.filter(([cmd]) => cmd !== "dashboard_sign_in"),
    ),
  ).not.toContain(token);
  await click("Manage");
  expect(screen.getByText(/Private/)).toBeVisible();
  expect(screen.queryByLabelText("Replace link")).toBeNull();
  await click("Disconnect");
  await click("Disconnect source");
});

it("opens provider consent and cancels the pending login when switching methods", async () => {
  const user = userEvent.setup();
  let complete!: (result: unknown) => void;
  let attempt = "";
  invoke.mockImplementation(async (cmd, args) => {
    if (cmd !== "dashboard_sign_in") return [];
    attempt = args.attempt;
    args.prompt.onmessage({
      url: "https://github.com/login/device",
      userCode: "AAAA-BBBB",
    });
    return new Promise((done) => {
      complete = done;
    });
  });
  render(<ConnectionSettings />);
  await user.click(
    await screen.findByRole("combobox", { name: "Connection method" }),
  );
  await user.click(screen.getByRole("option", { name: "GitHub" }));
  await user.click(screen.getByRole("button", { name: "Sign in with GitHub" }));
  expect(open).toHaveBeenCalledWith("https://github.com/login/device");
  expect(await screen.findByText("AAAA-BBBB")).toBeVisible();
  await user.click(screen.getByRole("combobox", { name: "Connection method" }));
  await user.click(screen.getByRole("option", { name: "Google Calendar" }));
  expect(invoke).toHaveBeenCalledWith("dashboard_cancel_sign_in", { attempt });
  await act(async () => complete({ account: "@stale", resources: [] }));
  expect(screen.queryByText("@stale")).toBeNull();
  expect(
    screen.getByRole("button", { name: "Sign in with Google" }),
  ).toBeVisible();
});

it("renders local all-day events, recurring meetings and privacy settings", () => {
  const raw = JSON.stringify({
    rows: [
      {
        id: "1",
        start: { date: "2026-10-01" },
        end: { date: "2026-10-02" },
        summary: "Workshop",
      },
      {
        id: "2",
        recurringEventId: "weekly",
        start: { dateTime: "2026-10-01T10:00:00-07:00" },
        end: { dateTime: "2026-10-01T11:00:00-07:00" },
      },
      {
        id: "3",
        recurringEventId: "weekly",
        start: { dateTime: "2026-10-08T10:00:00-07:00" },
        end: { dateTime: "2026-10-08T11:00:00-07:00" },
      },
      {
        id: "4",
        status: "cancelled",
        start: { date: "2026-10-01" },
        end: { date: "2026-10-02" },
      },
    ],
  });
  const meetings = googleEvents(raw, false);
  expect(meetings).toHaveLength(3);
  expect(meetings[0]).toMatchObject({
    title: "Workshop",
    allDay: true,
    start: new Date(2026, 9, 1).getTime(),
  });
  expect(meetings[2]).toMatchObject({
    series: "weekly",
    previous: meetings[1].start,
  });
  expect(googleEvents(raw, true).every((e) => e.title === "Busy")).toBe(true);
  // The meeting before the first one listed comes with it.
  const [next] = googleEvents(
    JSON.stringify({
      rows: [
        {
          id: "5",
          recurringEventId: "monthly",
          start: { dateTime: "2026-12-30T10:00:00-08:00" },
          end: { dateTime: "2026-12-30T11:00:00-08:00" },
          previous: { dateTime: "2026-11-25T10:00:00-08:00" },
        },
      ],
    }),
    false,
  );
  expect(next.previous).toBe(Date.parse("2026-11-25T10:00:00-08:00"));
});
