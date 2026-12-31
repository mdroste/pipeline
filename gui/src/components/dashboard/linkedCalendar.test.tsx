import { afterEach, expect, it, vi } from "vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { ConnectionSettings } from "./Sources";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {} }));
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it("clears the incomplete-list warning on a complete calendar refresh", async () => {
  const source = {
    id: "team",
    provider: "Google Calendar",
    label: "Seminars",
    projectId: "all",
    busy: true,
    minutes: 15,
    remember: true,
    projects: {},
  };
  invoke.mockImplementation(async (cmd) => {
    if (cmd === "dashboard_connections") return [source];
    if (cmd === "dashboard_feed") return "BEGIN:VCALENDAR";
    return [];
  });
  let truncated = ["series"];
  vi.stubGlobal(
    "Worker",
    class {
      onmessage!: (e: { data: unknown }) => void;
      postMessage({ busy }: { busy: boolean }) {
        if (busy) this.onmessage({ data: { events: [], truncated } });
      }
      terminate() {}
    },
  );
  render(<ConnectionSettings />);
  const refresh = await screen.findByRole("button", {
    name: "Refresh Seminars",
  });
  fireEvent.click(refresh);
  expect(await screen.findByText(/Incomplete list/)).toBeVisible();
  truncated = [];
  fireEvent.click(refresh);
  await waitFor(() => expect(screen.queryByText(/Incomplete list/)).toBeNull());
  fireEvent.click(screen.getByRole("button", { name: "Manage" }));
  expect(screen.getByText(/0 events in the next 60 days/)).toBeVisible();
});
