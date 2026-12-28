// Development-only samples for returning to work via Dashboard, Search,
// the project index, and Activity. Each board uses a separate sample library.
export function returningFixture(
  mode: string,
  data: Record<string, unknown>,
  project: { id: string; name: string },
  session: {
    id: string;
    title: string;
    updatedAt: string;
    workspaceId: string | null;
  },
  home: { tasks: unknown[]; notes: unknown[] },
) {
  const blank = mode === "empty";
  const library = "sample-returning-" + mode;
  data.dashboard_library = library;
  const index = data.workbench_project_index as {
    id: string;
    name: string;
    root: string | null;
  }[];
  if (home.tasks.length)
    Object.assign(index[0], {
      nextTask: {
        id: "task-1",
        title: "Add the commuting-zone robustness table to the appendix",
      },
    });
  if (blank) {
    data.workbench_project_index = [];
    data.workbench_list_workspaces = { workspaces: [] };
    data.automation_list = [];
  } else if (mode === "library") {
    index.push({
      ...index[0],
      id: "copy",
      root: "/Users/mike/Archive/minwage",
    });
    index[1].root = "/Users/mike/Papers/inventories";
  }
  data.workbench_project_tasks = ({
    workspaceId,
  }: {
    workspaceId: string;
  }) => ({
    records: workspaceId === project.id ? home.tasks : [],
    nextCursor: null,
  });
  const unfiled = {
    ...session,
    workspaceId: null,
    id: "unfiled",
    title: "Notes for the labor seminar",
  };
  const entries = blank
    ? [unfiled]
    : mode === "library"
      ? [session, unfiled]
      : [session];
  data.workbench_conversation_index = (args: {
    unfiled: boolean;
    archived: boolean;
    workspaceId?: string;
    query: string;
  }) => ({
    items: entries
      .filter(
        (s) =>
          !args.archived &&
          (!args.unfiled || !s.workspaceId) &&
          (!args.workspaceId || s.workspaceId === args.workspaceId) &&
          s.title.toLowerCase().includes(args.query.toLowerCase()),
      )
      .map((session) => ({
        session,
        projectName: session.workspaceId ? project.name : null,
      })),
    nextCursor: null,
  });
  const key = "pipeline.dashboard.v1.library:" + library;
  const titles = [
    "Coauthor meeting",
    "Read the referee response",
    "Research seminar",
    "Replication check",
    "Consultation on spillovers",
    "Revise the abstract",
    "Discuss the county sample",
  ];
  localStorage.setItem(
    key + ".plan",
    JSON.stringify({
      due: {},
      blocks: titles.slice(0, mode === "busy" ? 7 : 1).map((title, i) => {
        const start = Date.now() + (i + 1) * 86400000;
        return {
          id: String(i),
          title,
          start,
          end: start + 3600000,
          projectId: blank ? "all" : project.id,
        };
      }),
    }),
  );
  if (mode === "saved")
    localStorage.setItem(
      key,
      JSON.stringify({
        sized: true,
        active: "Today",
        views: [
          {
            id: "Today",
            name: "Today",
            projects: [index[1].id],
            tiles: [
              {
                id: "notes",
                kind: "attention",
                wide: false,
                rows: 3,
                scope: "follow",
              },
              {
                id: "chat",
                kind: "chats",
                wide: false,
                rows: 3,
                scope: project.id,
              },
              {
                id: "agenda",
                kind: "schedule",
                wide: true,
                rows: 5,
                scope: "follow",
              },
            ],
          },
          {
            id: "Activity",
            name: "Activity",
            projects: [],
            tiles: [
              {
                id: "usage",
                kind: "usage",
                wide: true,
                rows: 3,
                scope: "follow",
              },
            ],
          },
        ],
      }),
    );
  if (mode === "activity") {
    const turn = {
      sessionId: session.id,
      threadId: "fixture-thread",
      turnId: "fixture-turn",
      title: session.title,
      workspaceId: project.id,
      state: "running",
    };
    data.workbench_research_activity = {
      turns: [turn],
      jobs: [],
      pendingRequests: data.workbench_codex_pending_requests,
    };
  }
  if (mode === "project") {
    const brief = home.notes[0] as { body: string };
    brief.body +=
      " We compare restaurant employment on either side of state borders and test whether commuting patterns explain differences in the estimates. The revision addresses the sample definition and clustering in Table 4.";
    localStorage.setItem(
      "pipeline.project.recent-work." + project.id,
      JSON.stringify(
        ["analysis/event_study.do", "paper/main.tex", "tables/sample.csv"].map(
          (path, i) => ({
            id: path,
            title: path,
            location: { path, line: 12 },
            tab: "files",
            at: new Date(Date.now() - 3600000 * (i + 1)).toISOString(),
          }),
        ),
      ),
    );
  }
}
