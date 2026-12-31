import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  act,
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ProjectIndexItem } from "../../lib/projectIndex";
import { tile, type Kind } from "./layout";
import { usePlan } from "./plan";
import type { Props } from "./Rows";
import Capture from "./Capture";
import Code from "./Code";
import Deadlines from "./Deadlines";
import Pipeline from "./Pipeline";
import Writing, { added, streak } from "./Writing";
import { ymd } from "./days";
import Tasks from "./Tasks";
import Reading from "./Reading";
import Weekly from "./Weekly";
import { Citations, NewPapers } from "./Papers";
import { rankChain, ranking, reviewChain } from "./assistant";
import type { Connections, Feed } from "./feeds";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
const key = "pipeline.dashboard.v1./sections";
const project = (id: string, name: string, extra = {}): ProjectIndexItem => ({
  id,
  name,
  root: "/" + name,
  missingRootAt: null,
  updatedAt: "2026-12-01T00:00:00Z",
  brief: null,
  conversation: null,
  activity: null,
  nextTask: null,
  proposedNotes: 0,
  interruptedEdits: 0,
  ...extra,
});
const projects = [project("p0", "Prices"), project("p1", "Credit")];
const props = (kind: Kind, list = projects): Props => ({
  tile: tile(kind),
  projects: list,
  ids: ["all"],
  revision: 0,
  autoRevision: 0,
  refresh: vi.fn(),
});
beforeEach(() => {
  invoke.mockReset();
  localStorage.clear();
});
afterEach(cleanup);

it.each([
  { kind: "Next step", success: true, remount: false },
  { kind: "Action item", success: true, remount: true },
  { kind: "Next step", success: false, remount: true },
  { kind: "Action item", success: false, remount: false },
])(
  "keeps a second capture while saving a $kind (success $success, remount $remount)",
  async ({ kind, success, remount }) => {
    let finish!: () => void;
    invoke.mockImplementationOnce(
      () =>
        new Promise((resolve, reject) => {
          finish = () =>
            success ? resolve({ id: "saved" }) : reject(new Error("Offline"));
        }),
    );
    const user = userEvent.setup();
    const options = props("capture", [projects[0]]);
    const first = render(<Capture {...options} />);
    const editor = () => screen.getByRole("textbox", { name: "Capture" });
    const add = () => screen.getByRole("button", { name: "Add" });
    await user.click(screen.getByRole("radio", { name: kind }));
    await user.type(editor(), "First");
    await user.click(add());
    if (remount) {
      first.unmount();
      render(<Capture {...options} />);
    }
    expect(add()).toBeDisabled();
    await user.clear(editor());
    await user.type(editor(), "Second");
    await act(async () => finish());
    expect(editor()).toHaveValue("Second");
    expect(add()).toBeEnabled();
  },
);

it("keeps only the words typed after a capture that was being saved", async () => {
  let finish!: () => void;
  invoke.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finish = () => resolve({ id: "saved" });
      }),
  );
  const user = userEvent.setup();
  render(<Capture {...props("capture", [projects[0]])} />);
  const editor = screen.getByRole("textbox", { name: "Capture" });
  const add = screen.getByRole("button", { name: "Add" });
  await user.type(editor, "Check clustering");
  await user.click(add);
  await user.type(editor, "{Enter}Email editor");
  await act(async () => finish());
  expect(editor).toHaveValue("Email editor");
  expect(screen.getByText(`Added to ${projects[0].name}`)).toBeVisible();

  invoke.mockResolvedValueOnce({ id: "second" });
  await user.click(add);
  expect(invoke).toHaveBeenLastCalledWith("workbench_create_note", {
    request: expect.objectContaining({ body: "Email editor" }),
  });
  expect(editor).toHaveValue("");
});

it("captures a note or an action item into the chosen project", async () => {
  invoke.mockResolvedValue({ id: "made" });
  const user = userEvent.setup();
  render(<Capture {...props("capture")} />);
  const add = screen.getByRole("button", { name: "Add" });
  await user.type(
    screen.getByRole("textbox", { name: "Capture" }),
    "Check clustering",
  );
  expect(add).toBeDisabled();
  await user.click(screen.getByRole("combobox", { name: "Capture project" }));
  await user.click(screen.getByRole("option", { name: "Credit" }));
  await user.click(add);
  expect(invoke).toHaveBeenCalledWith("workbench_create_note", {
    request: expect.objectContaining({
      workspaceId: "p1",
      kind: "next_step",
      body: "Check clustering",
      state: "accepted",
      origin: "user",
    }),
  });
  expect(await screen.findByText("Added to Credit")).toBeVisible();
  await user.type(
    screen.getByRole("textbox", { name: "Capture" }),
    "Email editor",
  );
  await user.click(screen.getByRole("radio", { name: "Action item" }));
  await user.click(add);
  expect(invoke).toHaveBeenLastCalledWith("workbench_project_mutate", {
    request: expect.objectContaining({
      workspaceId: "p1",
      action: "createTask",
      objective: "Email editor",
    }),
  });
});

function Planned(p: Props) {
  const planning = usePlan(key);
  return <Deadlines {...p} planning={planning} />;
}
it("lists own deadlines with paper revision dates and keeps them on this computer", async () => {
  const soon = new Date();
  soon.setDate(soon.getDate() + 10);
  const user = userEvent.setup();
  render(
    <Planned
      {...props("deadlines", [
        project("p0", "Prices", {
          submission: {
            stage: "revise_resubmit",
            journal: "AER",
            submittedOn: null,
            dueOn: ymd(soon.getTime()),
            stageSince: null,
          },
        }),
      ])}
    />,
  );
  expect(screen.getByText("Revision for AER")).toBeVisible();
  expect(screen.getByText("In 10 days")).toBeVisible();
  await user.click(screen.getByRole("button", { name: /Add deadline/ }));
  await user.type(
    screen.getByRole("textbox", { name: "Deadline" }),
    "NSF report",
  );
  const day = new Date();
  day.setDate(day.getDate() + 3);
  await user.type(screen.getByLabelText("Date"), ymd(day.getTime()));
  // Every project is in view, so a date can belong to none of them.
  expect(
    screen.getByRole("combobox", { name: "Deadline project" }),
  ).toHaveTextContent("No project");
  await user.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("NSF report")).toBeVisible();
  expect(screen.getByText("In 3 days")).toBeVisible();
  const plan = JSON.parse(localStorage.getItem(key + ".plan")!);
  expect(plan.deadlines).toEqual([
    expect.objectContaining({ title: "NSF report", projectId: "all" }),
  ]);
  await user.click(screen.getByRole("button", { name: "Remove NSF report" }));
  expect(screen.queryByText("NSF report")).toBeNull();
});

it("moves a paper through the pipeline with the project’s own settings save", async () => {
  invoke.mockImplementation(async (command: string) =>
    command === "workbench_project_home"
      ? { settings: { revision: 4, body: { layout: "", ignoredPaths: [] } } }
      : { id: "home_p0" },
  );
  const user = userEvent.setup();
  render(
    <Pipeline
      {...props("pipeline", [
        project("p0", "Prices", {
          submission: {
            stage: "under_review",
            journal: "Journal of Labor Economics",
            submittedOn: "2026-09-02",
            dueOn: null,
            stageSince: "2026-09-02",
          },
        }),
        project("p1", "Credit"),
      ])}
    />,
  );
  expect(
    screen.getByText(/Under review · Journal of Labor Economics · Submitted/),
  ).toBeVisible();
  await user.click(screen.getByRole("button", { name: /^Prices/ }));
  await user.click(screen.getByRole("combobox", { name: "Stage" }));
  await user.click(screen.getByRole("option", { name: "Revise and resubmit" }));
  await user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() =>
    expect(invoke).toHaveBeenCalledWith("workbench_project_mutate", {
      request: expect.objectContaining({
        workspaceId: "p0",
        action: "saveHome",
        expectedRevision: 4,
        settings: expect.objectContaining({
          layout: "",
          submission: expect.objectContaining({
            stage: "revise_resubmit",
            stageSince: ymd(Date.now()),
          }),
        }),
      }),
    }),
  );
  expect(screen.getByRole("button", { name: "Add paper" })).toBeVisible();
});

it("lists recent runs failures first with the shared status words", async () => {
  invoke.mockResolvedValue([
    {
      id: "r1",
      workspaceId: "p0",
      adapter: "stata",
      command: ["stata", "-b", "do", "code/clean.do"],
      outcome: "completed",
      startedAt: null,
      endedAt: null,
      exitStatus: 0,
      createdAt: "2026-12-02T00:00:00Z",
    },
    {
      id: "r2",
      workspaceId: "p1",
      adapter: "python",
      command: ["python", "analysis/fit.py"],
      outcome: "failed",
      startedAt: null,
      endedAt: null,
      exitStatus: 1,
      createdAt: "2026-12-01T00:00:00Z",
    },
  ]);
  render(<Code {...props("code")} />);
  const rows = await screen.findAllByRole("button", { name: /\.(do|py)/ });
  expect(rows.map((r) => r.textContent)).toEqual([
    expect.stringContaining("fit.py"),
    expect.stringContaining("clean.do"),
  ]);
  expect(within(rows[0]).getByText("Failed")).toBeVisible();
  expect(invoke).toHaveBeenCalledWith("workbench_recent_executions", {
    workspaceIds: ["p0", "p1"],
    limit: 3,
  });
});

it("turns daily word counts into words added, a week total and a streak", async () => {
  const day = (back: number) => ymd(Date.now() - back * 86_400_000);
  const days = {
    [day(3)]: 1000,
    [day(2)]: 1600,
    [day(1)]: 2200,
    [day(0)]: 2900,
  };
  const series = added(days);
  expect(series.slice(-3).map((d) => d.words)).toEqual([600, 600, 700]);
  expect(streak(series, 500)).toBe(3);
  expect(streak(series, 650)).toBe(1);
  invoke.mockResolvedValue([{ workspaceId: "p0", days }]);
  render(
    <Writing {...props("writing")} tile={{ ...tile("writing"), goal: 500 }} />,
  );
  expect(
    await screen.findByText("700 words today · 1,900 this week · 3-day streak"),
  ).toBeVisible();
  expect(
    screen.getByRole("img", { name: /Words added each day/ }).children,
  ).toHaveLength(84);
});

const feed = (extra: Partial<Feed>): Feed =>
  ({
    id: "f",
    provider: "Todoist",
    label: "Tasks",
    projectId: "all",
    busy: false,
    minutes: 15,
    remember: true,
    projects: {},
    events: [],
    issues: [],
    tasks: [],
    works: [],
    updated: 1,
    ...extra,
  }) as Feed;
const connections = (feeds: Feed[]) =>
  ({ feeds, ready: true }) as unknown as Connections;

it("lists open tasks from Todoist and Trello soonest first", () => {
  const soon = ymd(Date.now() + 2 * 86_400_000);
  render(
    <Tasks
      {...props("tasks")}
      showSources={vi.fn()}
      connections={connections([
        feed({
          tasks: [
            {
              id: "1",
              title: "Someday",
              due: null,
              url: "https://app.todoist.com/app/task/1",
              list: "",
            },
            {
              id: "2",
              title: "Email editor",
              due: soon,
              url: "https://app.todoist.com/app/task/2",
              list: "",
            },
          ],
        }),
        feed({
          id: "t",
          provider: "Trello cards",
          label: "Board",
          tasks: [
            {
              id: "c",
              title: "Rerun tables",
              due: null,
              url: "https://trello.com/c/x",
              list: "Doing",
            },
          ],
        }),
      ])}
    />,
  );
  const rows = screen.getAllByRole("button").map((b) => b.textContent);
  expect(rows[0]).toContain("Email editor");
  expect(rows[0]).toContain("In 2 days");
  expect(screen.getByText(/Trello · Doing/)).toBeVisible();
});

it("offers the source a section still needs", async () => {
  const user = userEvent.setup();
  const showSources = vi.fn();
  const connect = () =>
    screen.getByRole("button", { name: "Connect a source" });
  const none = { connections: connections([]), showSources };
  const view = render(<Tasks {...props("tasks")} {...none} />);
  expect(screen.getByText("No task source connected.")).toBeVisible();
  await user.click(connect());
  view.rerender(<Citations {...props("citations")} {...none} />);
  expect(screen.getByText("No OpenAlex source connected.")).toBeVisible();
  await user.click(connect());
  expect(showSources).toHaveBeenCalledTimes(2);
  view.rerender(
    <Citations
      {...props("citations")}
      {...none}
      connections={connections([
        feed({ provider: "OpenAlex", resource: "Paper searches only" }),
      ])}
    />,
  );
  expect(
    screen.getByText("The OpenAlex source has no author to follow."),
  ).toBeVisible();
});

it("offers search terms for a New papers section without any", async () => {
  const user = userEvent.setup();
  const customize = vi.fn();
  render(
    <NewPapers {...props("papers")} setup={vi.fn()} customize={customize} />,
  );
  expect(await screen.findByText("No search terms yet.")).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Choose search terms" }));
  expect(customize).toHaveBeenCalledOnce();
});

it("merges the reading inbox with recent Zotero items and marks a paper read", async () => {
  invoke.mockImplementation(async (command: string) => {
    if (command === "workbench_reading_queue")
      return [
        {
          id: "a1",
          workspaceId: "p0",
          title: "Border effects",
          provider: "explicit_url",
          retrievedAt: "2026-12-10T00:00:00Z",
          url: null,
        },
      ];
    if (command === "workbench_zotero_recent")
      return [
        {
          key: "Z1",
          title: "Monopsony",
          authors: "Card",
          year: "2022",
          added: "2026-12-12T00:00:00Z",
          doi: "10.1/x",
          url: null,
        },
      ];
    return {};
  });
  const user = userEvent.setup();
  render(
    <Reading {...props("reading")} tile={{ ...tile("reading"), zotero: "" }} />,
  );
  const rows = await screen.findAllByRole("button", {
    name: /Monopsony|Border effects/,
  });
  expect(rows[0]).toHaveTextContent("Monopsony");
  expect(screen.getByText(/Zotero · Card · 2022/)).toBeVisible();
  await user.click(
    screen.getByRole("button", { name: "Mark read · Border effects" }),
  );
  expect(invoke).toHaveBeenCalledWith(
    "workbench_reading_state",
    expect.objectContaining({ workspaceId: "p0", id: "a1", state: "read" }),
  );
});

it("tags citations not seen before and remembers them", async () => {
  vi.useFakeTimers();
  try {
    const work = {
      id: "W9",
      title: "Builds on you",
      authors: "Ada",
      venue: "JLE",
      date: "2026-12-01",
      url: null,
      doi: null,
      cites: ["My paper"],
      source: "OpenAlex" as const,
    };
    render(
      <Citations
        {...props("citations")}
        showSources={vi.fn()}
        connections={connections([
          feed({ provider: "OpenAlex", resource: "Ada", works: [work] }),
        ])}
      />,
    );
    expect(screen.getByText("New")).toBeVisible();
    expect(screen.getByText(/Cites My paper · JLE/)).toBeVisible();
    await act(async () => {
      vi.advanceTimersByTime(4500);
    });
    expect(
      JSON.parse(localStorage.getItem("pipeline.dashboard.citations.seen")!),
    ).toEqual(["W9"]);
  } finally {
    vi.useRealTimers();
  }
});

it("shows new papers with arXiv’s acknowledgement and switches to the weekly ranking", async () => {
  invoke.mockImplementation(
    async (command: string, args: { stepId?: string }) => {
      if (command === "dashboard_papers")
        return {
          works: [
            {
              id: "arXiv:1",
              title: "Fresh result",
              authors: "Bo",
              venue: "",
              date: "2026-12-15",
              url: "https://arxiv.org/abs/1",
              doi: null,
              source: "arXiv",
            },
          ],
          attribution:
            "Thank you to arXiv for use of its open access interoperability.",
          problems: [],
        };
      if (command === "automation_result")
        return args.stepId === "search"
          ? {
              output: {
                works: [
                  {
                    id: "arXiv:2",
                    title: "Ranked paper",
                    authors: "",
                    venue: "",
                    date: "2026-12-14",
                    url: null,
                    doi: null,
                    source: "arXiv",
                  },
                ],
              },
              updatedAt: Math.floor(Date.now() / 1000),
            }
          : {
              output: {
                answer:
                  'Here you go: [{"id":"arXiv:2","reason":"Same design as yours"}]',
              },
              updatedAt: Math.floor(Date.now() / 1000),
            };
      return null;
    },
  );
  const change = vi.fn();
  const view = render(
    <NewPapers
      {...props("papers")}
      tile={{ ...tile("papers"), query: "minimum wage" }}
      setup={change}
      customize={vi.fn()}
    />,
  );
  expect(await screen.findByText("Fresh result")).toBeVisible();
  expect(screen.getByText(/Thank you to arXiv/)).toBeVisible();
  expect(
    screen.getByRole("button", { name: "Rank weekly with the assistant" }),
  ).toBeVisible();
  view.unmount();
  render(
    <NewPapers
      {...props("papers")}
      tile={{ ...tile("papers"), query: "minimum wage", automation: "sched" }}
      setup={change}
      customize={vi.fn()}
    />,
  );
  expect(await screen.findByText("Ranked paper")).toBeVisible();
  expect(screen.getByText(/Same design as yours/)).toBeVisible();
});

it("summarizes the week per project and shows the assistant’s last review", async () => {
  invoke.mockImplementation(async (command: string) =>
    command === "workbench_weekly_digest"
      ? {
          days: 7,
          since: "",
          projects: [
            {
              project: "Prices",
              projectId: "p0",
              wordsAdded: 1200,
              notesAccepted: 2,
              notes: [],
              actionItemsCompleted: 1,
              actionItems: [],
              conversations: 0,
              conversationTitles: [],
              codeRuns: 3,
              failedRuns: 1,
            },
          ],
        }
      : {
          output: { answer: "Prices moved forward." },
          updatedAt: Math.floor(Date.now() / 1000),
        },
  );
  render(
    <Weekly
      {...props("review")}
      tile={{ ...tile("review"), automation: "s" }}
      setup={vi.fn()}
    />,
  );
  expect(await screen.findByText("Prices moved forward.")).toBeVisible();
  expect(
    screen.getByText(
      "1,200 words · 2 notes · 1 action item done · 3 runs (1 failed)",
    ),
  ).toBeVisible();
});

it("builds weekly Automations with a cap and reads a ranking from the reply", () => {
  const chain = rankChain("minimum wage");
  expect(chain.steps.map((s) => s.kind)).toEqual(["paperSearch", "workspace"]);
  expect(chain.limits.maxApiCostCents).toBe(25);
  expect(reviewChain().steps[0]).toMatchObject({ kind: "digest", days: 7 });
  expect(ranking({ answer: "nothing useful" })).toEqual([]);
  expect(ranking({ answer: '[{"id":"a","reason":"why"},{"x":1}]' })).toEqual([
    { id: "a", reason: "why" },
  ]);
});
