import type { ProjectHome } from "../src/lib/projectClient";
import { endFloatsFixture } from "./endFloatsFixture";
import { historyFixture, projectMapFixture } from "./projectMapFixture";
import type {
  Workspace,
  WorkbenchSession,
} from "../src/lib/workbench/sessionTypes";

/** Rich, disposable data for the real overview. Never connects to native IPC. */
export function overviewFixture(
  home: ProjectHome,
  workspace: Workspace,
  session: WorkbenchSession,
) {
  const at = (hours: number) =>
    new Date(Date.now() - hours * 3_600_000).toISOString();
  const record = <T>(id: string, kind: string, body: T) => ({
    id,
    kind,
    workspaceId: workspace.id,
    revision: 1,
    updatedAt: at(1),
    body,
  });
  workspace.name = "Local credit & firm investment";
  workspace.root = "/research/local-credit";
  session.title = "Robustness checks for referee 2";
  session.draft = "Compare the estimates with the leave-one-out sample.";
  session.updatedAt = at(0.5);
  home.settings.body.manuscriptRevisionId = home.papers[0].revision!.id;
  home.papers[0].paper.title = workspace.name;
  home.papers.forEach((p) => {
    p.revision!.capturedAt = at(1);
  });
  home.notes[0].body =
    "How does local credit supply shape firms’ investment after a monetary shock?";
  home.notes[1].kind = "assumption";
  home.notes[1].body = "Credit exposure is measured before the policy shock.";
  home.notes[1].updatedAt = at(1);
  home.tasks[0].body.objective = "Check the leave-one-out estimates";
  home.tasks.push(
    ...["Reconcile sample definitions", "Complete the response letter"].map(
      (objective, i) => ({
        ...home.tasks[0],
        id: `task-${i}`,
        body: { ...home.tasks[0].body, objective },
      }),
    ),
  );
  Object.assign(home, {
    changes: ["Clarify identification", "Update the Table 3 discussion"].map(
      (instruction, i) =>
        record(`edit-${i}`, "change", { state: "review", instruction }),
    ),
    workingCopyChanged: 3,
    workingCopyStatus: "3 source files changed since the current import",
    inventory: record("files", "inventory", {
      capturedAt: at(0.1),
      complete: true,
      rootIdentity: "fixture",
      warnings: [],
      files: ["paper.tex", "results.tex", "appendix.tex"].map((path) => ({
        path,
        hash: "updated",
        size: 1200,
        executable: false,
        status: "current",
      })),
    }),
  });
  localStorage.setItem(
    `pipeline.project.visit.${workspace.id}`,
    JSON.stringify({
      version: 1,
      lastActive: at(24),
      since: null,
      baseline: null,
      latest: { "paper.tex": "old" },
    }),
  );
  const repository = {
    branch: "revision/r1",
    head: "1111111",
    upstream: "origin/revision/r1",
    ahead: 1,
    behind: 0,
    fetchedAt: at(2),
    changed: 2,
    untracked: 0,
    conflicts: 0,
    changedPaths: ["paper.tex", "results.tex"],
    remote: {
      name: "origin",
      host: "github.com",
      owner: "example",
      repo: "local-credit",
      webUrl: "https://github.com/example/local-credit",
    },
    commits: [
      {
        sha: "1111111",
        author: "Researcher",
        date: at(3),
        subject: "Update revision estimates",
      },
    ],
    incoming: [],
  };
  const COMMENTS = [
    "Cluster the standard errors at the bank holding company level.",
    "Show the event study with a longer pre-period.",
    "Explain why the sample drops firms with fewer than 50 employees.",
    "Add a placebo test using the 2004 shock.",
  ];
  const responses = Array.from({ length: 24 }, (_, i) =>
    record(`response-${i}`, "response", {
      source: {
        kind: "comment",
        comment: {
          number: `R${i < 12 ? 1 : 2}.${(i % 12) + 1}`,
          text: COMMENTS[i % COMMENTS.length],
        },
      },
      decision: {
        number: `${i + 1}`,
        category: "missing_robustness",
        severity: "medium",
        intendedResponse: "",
        taskId: null,
        manuscriptRevisionId: null,
        applicationId: null,
        evidenceAnchorIds: [],
        rationale: "",
        disputedPremise: "",
        counterargument: "",
        reportsAnalysisAdded: false,
        disposition: i < 18 ? "addressed" : i < 20 ? "investigating" : "open",
        draft: i < 21 ? "Reply prepared." : "",
        resolvingCheck: "",
        executionId: null,
      },
      flags: [],
    }),
  );
  const builds = [
    record("build", "build", {
      recordType: "receipt",
      outcome: "completed",
      diagnostics: [],
    }),
  ];
  const runs = [
    {
      run_id: "review",
      created: at(4),
      duration_secs: 60,
      input_path: `${workspace.root}/paper.tex`,
      input_name: "paper.tex",
      profile_name: "Full paper review",
      status: "done",
      failed_steps: [],
      title: "Referee preparation",
    },
  ];
  const sample = projectMapFixture();
  // `?nopaper` shows a folder of code with no LaTeX paper in it.
  const bare = new URLSearchParams(location.search).has("nopaper");
  // `?endfloats` keeps every table and figure in a section at the end.
  const atTheEnd = new URLSearchParams(location.search).has("endfloats");
  // `?slow` answers the map after 2.5 s and the checks after 4 s, as a large
  // folder does on its first reading.
  const slow = new URLSearchParams(location.search).has("slow");
  const later = <T>(value: T, ms: number) =>
    slow
      ? new Promise<T>((resolve) => setTimeout(() => resolve(value), ms))
      : value;
  const map = atTheEnd
    ? endFloatsFixture(sample.map)
    : bare
      ? {
          ...sample.map,
          state: "no_paper",
          paper: null,
          built: null,
          sections: [],
          exhibits: [],
          references: [],
          numbers: [],
        }
      : sample.map;
  const checks = bare
    ? {
        ...sample.checks,
        checks: sample.checks.checks.filter(
          (check) => check.group === "replication",
        ),
      }
    : sample.checks;
  return (
    command: string,
    args: {
      kind?: string;
      key?: string;
      since?: string;
      request?: { action?: string };
    },
  ) => {
    if (command === "workbench_project_map") return later(map, 2500);
    if (command === "workbench_project_checks") return later(checks, 4000);
    if (command === "workbench_project_since")
      return bare
        ? { ...historyFixture(args.since ?? "").since, changes: [] }
        : historyFixture(args.since ?? "").since;
    if (command === "workbench_project_history") return historyFixture("").page;
    if (command === "workbench_project_map_dismiss") {
      map.numbers = map.numbers.filter((note) => note.key !== args.key);
      return null;
    }
    if (command === "workbench_project_earlier")
      return {
        path: (args as { path?: string }).path ?? "",
        repository: true,
        kind: "text",
        mime: null,
        commit: {
          sha: "4f1c2d0",
          author: "A. Rivera",
          date: new Date(Date.now() - 6 * 86_400_000).toISOString(),
          subject: "Split heterogeneity by firm size",
        },
        uncommitted: false,
        earlier:
          "Exposure × small firm & 0.143 & 0.139 \\\\\nExposure × large firm & 0.062 & 0.058 \\\\\nObservations & 48,210 & 48,210 \\\\",
        now: "Exposure × small firm & 0.151 & 0.139 \\\\\nExposure × large firm & 0.062 & 0.058 \\\\\nObservations & 48,210 & 48,210 \\\\",
        tooLarge: false,
        readings: [],
      };
    if (command === "workbench_list_executions") return [];
    if (command === "workbench_list_execution_profiles")
      return map.scripts.map((script) => ({
        id: `profile:${script.path}`,
        name: script.path,
        inputs: [script.path],
        testStatus: "passed",
        timeoutSeconds: 1800,
      }));
    if (command === "workbench_preview_host_execution") {
      const profile = String((args as { profileId?: string }).profileId);
      const path = profile.replace("profile:", "");
      return {
        profileId: profile,
        fingerprint: `fingerprint:${path}`,
        command: path.endsWith(".R")
          ? ["Rscript", path]
          : ["stata-mp", "-b", "do", path],
        cwd: ".",
        authorized: path.endsWith(".R"),
      };
    }
    if (command === "workbench_studio_records")
      return args.kind === "response"
        ? responses
        : args.kind === "build"
          ? builds
          : [];
    if (
      command === "workbench_repository_status" ||
      command === "workbench_repository_fetch"
    )
      return repository;
    if (command === "list_runs") return runs;
    if (command === "workbench_project_review_links") return [];
    if (command === "list_projects")
      return {
        projects: [
          {
            id: "reviews",
            name: "Project reviews",
            run_ids: ["review"],
            revision_list: { workspace_id: workspace.id },
          },
        ],
        warnings: [],
      };
    if (command === "sync_project_issue_ledger")
      return {
        issues: Array.from({ length: 5 }, (_, i) => ({
          id: `finding-${i}`,
          title: i ? "Clarify specification" : "Sample definition differs",
          severity: "high",
          status: i ? "open" : "regressed",
        })),
      };
    if (
      command === "workbench_project_mutate" &&
      ["refresh", "checkForChanges"].includes(args.request?.action ?? "")
    )
      return home;
    if (command === "workbench_project_check_for_changes") return 1;
    return undefined;
  };
}
