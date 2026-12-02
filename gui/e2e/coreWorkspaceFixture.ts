// Used only by app-full.html?coreWorkspace=1. No native commands are reachable.
export function coreWorkspaceFixture(workspaceId: string) {
  const run = {
    id: "fixture-run",
    workspaceId,
    sessionId: null,
    profileId: "fixture-profile",
    adapter: "python",
    command: ["python", "replicate.py"],
    cwd: "/fixtures/research",
    inputManifest: {},
    dependencyHash: "fixture",
    outcome: "completed",
    startedAt: "2026-12-01T12:00:00Z",
    endedAt: "2026-12-01T12:00:02Z",
    exitStatus: 0,
    stdout: null,
    stderr: null,
    outputManifest: {},
    validation: {},
    snapshotConsistency: "complete",
    createdAt: "2026-12-01T12:00:00Z",
  };
  return {
    workbench_list_executions: [run],
    workbench_list_execution_profiles: [
      {
        id: "fixture-profile",
        workspaceId,
        name: "replicate.py",
        adapter: "python",
        argv: ["python", "replicate.py"],
        cwd: "/fixtures/research",
        environment: {},
        inputs: ["replicate.py"],
        outputs: [],
        timeoutSeconds: 300,
        testedAt: "2026-12-01T11:00:00Z",
        testStatus: "passed",
        revision: 1,
      },
    ],
    workbench_job_log: ({
      stream,
      offset,
    }: {
      stream: string;
      offset: number;
    }) => {
      const text =
        stream === "stdout"
          ? "Loaded 2,448 observations\nFitting county-pair model…\nEstimate: -0.042 (SE 0.019)\nSaved output/table4.tex\n"
          : "";
      return {
        text: text.slice(offset),
        nextOffset: text.length,
        truncated: false,
      };
    },
    workbench_preview_host_execution: {
      profileId: "fixture-profile",
      authorized: true,
    },
    workbench_run_execution: run,
    workbench_cancel_execution: null,
  };
}
