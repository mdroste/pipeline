import { act, cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { router } from "../../lib/router";
import type { ProjectIndexItem } from "../../lib/projectIndex";
import Capture from "./Capture";
import Code from "./Code";
import KindSettings from "./KindSettings";
import type { Connections } from "./feeds";
import { isFiltered, tile, type Kind, type Tile } from "./layout";
import { Citations, NewPapers } from "./Papers";
import { Commits } from "./Research";
import type { Props } from "./Rows";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

const props = (kind: Kind, revision = 0): Props => ({
  tile: tile(kind),
  projects: [],
  ids: ["all"],
  revision,
  autoRevision: revision,
  refresh: vi.fn(),
});
const work = (id: string) => ({
  id,
  title: "Paper " + id,
  authors: "Ada",
  venue: "",
  date: "2026-12-15",
  url: null,
  doi: null,
  source: "arXiv" as const,
});
const found = (id: string, problems: string[] = []) => ({
  works: [work(id)],
  attribution: null,
  problems,
});
beforeEach(() => {
  invoke.mockReset();
  localStorage.clear();
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

it("asks again on Refresh only for a search a service didn’t answer", async () => {
  invoke
    .mockResolvedValueOnce(found("1", ["arXiv: timed out"]))
    .mockResolvedValue(found("2"));
  const papers = (revision: number) => (
    <NewPapers
      {...props("papers", revision)}
      tile={{ ...tile("papers"), id: "t", query: "border effects" }}
      setup={vi.fn()}
      customize={vi.fn()}
    />
  );
  const view = render(papers(0));
  expect(await screen.findByText("Paper 1")).toBeVisible();
  view.rerender(papers(1));
  expect(await screen.findByText("Paper 2")).toBeVisible();
  view.rerender(papers(2));
  await act(async () => {});
  expect(invoke).toHaveBeenCalledTimes(2);
});

it("reuses successful paper searches for one hour and refreshes expired results", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  const start = Date.now();
  invoke.mockResolvedValueOnce(found("first")).mockResolvedValue(found("new"));
  const papers = (revision: number) => (
    <NewPapers
      {...props("papers", revision)}
      tile={{ ...tile("papers"), query: "trade policy" }}
      setup={vi.fn()}
      customize={vi.fn()}
    />
  );
  const view = render(papers(0));
  expect(await screen.findByText("Paper first")).toBeVisible();
  vi.setSystemTime(start + 3_599_999);
  view.rerender(papers(1));
  await act(async () => {});
  expect(invoke).toHaveBeenCalledTimes(1);
  vi.setSystemTime(start + 3_600_000);
  view.rerender(papers(2));
  expect(await screen.findByText("Paper new")).toBeVisible();
  expect(invoke).toHaveBeenCalledTimes(2);
});

it("searches for finished terms, not for every letter", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
  const change = vi.fn();
  render(<KindSettings item={tile("papers")} change={change} />);
  const field = screen.getByRole("textbox", { name: "Search terms" });
  await user.type(field, "minimum wage");
  expect(change).not.toHaveBeenCalled();
  act(() => void vi.advanceTimersByTime(1000));
  expect(change.mock.calls).toEqual([[{ query: "minimum wage" }]]);
  await user.type(field, " jobs{Enter}");
  expect(change).toHaveBeenLastCalledWith({ query: "minimum wage jobs" });
});

it("doesn’t call a paper search’s own terms a filter", () => {
  expect(isFiltered({ ...tile("papers"), query: "wages" })).toBe(false);
  expect(isFiltered({ ...tile("chats"), query: "wages" })).toBe(true);
});

it("shows how old a ranking is and searches again once it stops coming", async () => {
  let days = 2;
  invoke.mockImplementation(
    async (command: string, args: { stepId?: string }) =>
      command === "dashboard_papers"
        ? found("live")
        : {
            output:
              args.stepId === "search"
                ? { works: [work("ranked")] }
                : { answer: '[{"id":"ranked","reason":"Same design"}]' },
            updatedAt: Math.floor(Date.now() / 1000) - days * 86400,
          },
  );
  const papers = (schedule: string) => (
    <NewPapers
      {...props("papers")}
      tile={{ ...tile("papers"), query: schedule, automation: schedule }}
      setup={vi.fn()}
      customize={vi.fn()}
    />
  );
  const view = render(papers("fresh"));
  expect(await screen.findByText("Paper ranked")).toBeVisible();
  expect(screen.getByText(/^Ranked /)).toBeVisible();
  view.unmount();
  days = 20;
  render(papers("stopped"));
  expect(await screen.findByText("Paper live")).toBeVisible();
  expect(screen.queryByText("Paper ranked")).toBeNull();
});

it("remembers as seen only the citations that were on screen", async () => {
  vi.useFakeTimers();
  const connections = {
    ready: true,
    feeds: [
      {
        id: "f",
        provider: "OpenAlex",
        projectId: "all",
        resource: "Ada",
        works: ["1", "2", "3", "4", "5"].map(work),
      },
    ],
  } as unknown as Connections;
  render(
    <Citations
      {...props("citations")}
      connections={connections}
      showSources={vi.fn()}
    />,
  );
  await act(async () => void vi.advanceTimersByTime(4500));
  expect(
    JSON.parse(localStorage.getItem("pipeline.dashboard.citations.seen")!),
  ).toEqual(["1", "2", "3"]);
});

it("keeps captured text until it is added, wherever the section goes", async () => {
  const user = userEvent.setup();
  const item: Tile = tile("capture");
  const view = render(<Capture {...props("capture")} tile={item} />);
  await user.type(
    screen.getByRole("textbox", { name: "Capture" }),
    "Check the weights",
  );
  view.unmount();
  render(<Capture {...props("capture")} tile={item} />);
  expect(screen.getByRole("textbox", { name: "Capture" })).toHaveValue(
    "Check the weights",
  );
});

it("shows and opens work done in a project’s other folders", async () => {
  const run = { adapter: "stata", command: ["clean.do"], outcome: "completed" };
  const commit = (sha: string, date: string) => ({
    sha,
    date,
    subject: "Commit " + sha,
    author: "Lisa",
    files: [],
  });
  invoke.mockImplementation(
    async (command: string, args: { workspaceId?: string }) => {
      if (command === "workbench_recent_executions")
        return [
          {
            ...run,
            id: "r",
            workspaceId: "p0",
            folderId: "code",
            folderName: "Code",
            createdAt: "2026-12-01T00:00:00Z",
          },
        ];
      if (command === "workbench_project_folders")
        return [
          { id: "p0", name: "Paper", main: true, root: "/paper" },
          { id: "code", name: "Code", main: false, root: "/code" },
          { id: "data", name: "Data", main: false, root: "/data" },
        ];
      if (args.workspaceId === "data") throw "Not a repository";
      return {
        commits: [
          args.workspaceId === "code"
            ? commit("c2", "2026-12-02T00:00:00Z")
            : commit("p1", "2026-12-01T00:00:00Z"),
        ],
      };
    },
  );
  const user = userEvent.setup();
  const list = [{ id: "p0", name: "Prices", root: "/paper" }];
  const shared = { projects: list as unknown as ProjectIndexItem[] };
  render(<Code {...props("code")} {...shared} />);
  await user.click(await screen.findByText(/Stata · Prices \/ Code/));
  expect(router.route).toMatchObject({
    projectId: "p0",
    destination: "files",
    folderId: "code",
  });
  cleanup();

  render(<Commits {...props("commits")} {...shared} />);
  await user.click(await screen.findByText("Commit c2"));
  expect(screen.getByText("Commit p1")).toBeVisible();
  expect(screen.getByText(/Data: Not a repository/)).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Changes · Prices" }));
  expect(router.route).toMatchObject({
    destination: "version-control",
    folderId: "code",
  });
});
