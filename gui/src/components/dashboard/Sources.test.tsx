import { afterEach, it, expect, vi } from "vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  act,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { ConnectionSettings } from "./Sources";
import DialogService from "../DialogService";
import { standInForDialogs } from "../../test/dialogElement";
import { useFeeds } from "./feeds";
const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {} }));
standInForDialogs();
afterEach(cleanup);

function DashboardConsumer() {
  const { feeds } = useFeeds();
  return <div>{feeds.map((f) => f.issues.map((i) => i.title))}</div>;
}

it("restores metadata without fetching in Settings, handles save failure and ignores a late refresh after disconnect", async () => {
  const user = userEvent.setup();
  const source = {
    id: "saved",
    provider: "GitHub",
    label: "Seminar paper",
    projectId: "all",
    busy: false,
    minutes: 15,
    remember: true,
    projects: {},
  };
  let fail = true;
  let resolve!: (data: string) => void;
  invoke.mockImplementation(async (cmd, args) => {
    if (cmd === "workbench_project_index")
      return [{ name: "Prices", id: "p1" }];
    if (cmd === "dashboard_feed")
      return new Promise<string>((done) => {
        resolve = done;
      });
    if (cmd !== "dashboard_connections") throw Error(cmd);
    const { change } = args;
    if (change.action === "list") return [source];
    if (change.action === "remove") return [];
    if (fail) throw "Couldn’t save connections on this computer.";
    return [{ ...source, ...change }];
  });
  const settings = render(<ConnectionSettings />);
  expect(await screen.findByText("Seminar paper")).toBeVisible();
  expect(invoke).not.toHaveBeenCalledWith("dashboard_feed", expect.anything());
  const click = (name: string) =>
    user.click(screen.getByRole("button", { name }));
  await click("Manage");
  expect(screen.getByLabelText("Replace link")).toHaveValue("");
  fireEvent.change(screen.getByLabelText("Display name"), {
    target: { value: "New label" },
  });
  await user.click(screen.getByRole("combobox", { name: "Refresh interval" }));
  await user.click(screen.getByRole("option", { name: "Every 30 minutes" }));
  await user.click(
    screen.getByRole("combobox", { name: "Link source to project" }),
  );
  await user.click(screen.getByRole("option", { name: "Prices" }));
  await click("Save changes");
  expect(await screen.findByRole("alert")).toHaveTextContent("Couldn’t save");
  expect(screen.getByText("Seminar paper")).toBeVisible();
  fail = false;
  await click("Save changes");
  expect(invoke).toHaveBeenCalledWith("dashboard_connections", {
    change: expect.objectContaining({
      id: "saved",
      address: undefined,
      projectId: "p1",
      minutes: 30,
      remember: true,
      label: "New label",
    }),
  });
  expect(await screen.findByText("New label")).toBeVisible();
  settings.unmount();
  render(<DashboardConsumer />);
  await waitFor(() =>
    expect(invoke).toHaveBeenCalledWith("dashboard_feed", { id: "saved" }),
  );
  render(
    <DialogService>
      <ConnectionSettings />
    </DialogService>,
  );
  await click("Manage");
  await click("Disconnect");
  await click("Disconnect source");
  await act(async () =>
    resolve(
      JSON.stringify([
        {
          title: "Late result",
          number: 9,
          html_url: "https://github.com/test/test/issues/9",
        },
      ]),
    ),
  );
  expect(screen.queryByText("Late result")).toBeNull();
  expect(screen.queryByText("New label")).toBeNull();
  expect(screen.getByLabelText("Source link")).toBeVisible();
});
