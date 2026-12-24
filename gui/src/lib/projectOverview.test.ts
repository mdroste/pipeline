import { beforeEach, describe, expect, it } from "vitest";
import type { ProjectHome } from "./projectClient";
import type { PaperWithRevision } from "./workbench/researchTypes";
import type { WorkbenchSession } from "./workbench/sessionTypes";
import type { ProjectIssue } from "./reviewCollectionTypes";
import type { RunSummary } from "./reviewTypes";
import type { RepositoryStatus } from "./repositoryClient";
import { NO_SIGNALS } from "./project-overview/types";
import {
  VISIT_GAP_MS,
  diffFiles,
  recordVisit,
} from "./project-overview/visits";
import { arrangeOverview } from "./project-overview/arrange";
import {
  briefNotes,
  leftOff,
  savedNextStep,
} from "./project-overview/conversations";
import {
  currentManuscript,
  draftBlock,
  isThinProject,
} from "./project-overview/manuscript";
import { repositoryBlock } from "./project-overview/repository";
import { roundBlock, syncBlock } from "./project-overview/review";
import { sinceBlock } from "./project-overview/since";
import { underRoot } from "./project-overview/projectPaths";
import type { OverviewBlock, ProjectSignals } from "./project-overview/types";

function home(patch: Partial<ProjectHome> = {}): ProjectHome {
  return {
    settings: {
      id: "home",
      workspaceId: "ws",
      kind: "home",
      revision: 1,
      updatedAt: "2026-09-01T00:00:00Z",
      body: {
        manuscriptRevisionId: null,
        baselineExecutionId: null,
        briefNoteIds: [],
        excludedNoteIds: [],
        ignoredPaths: [],
        layout: "",
      },
    },
    notes: [],
    noteHistory: [],
    tasks: [],
    anchors: [],
    papers: [],
    executions: [],
    ledger: {
      claims: [],
      evidence: [],
      staleClaims: [],
      unsupportedAcceptedClaims: [],
    },
    inventory: null,
    changes: [],
    applications: [],
    contextPreview: "",
    workingCopyStatus: "",
    fileAcceptance: true,
    ...patch,
  };
}
const paper = (id: string, capturedAt: string): PaperWithRevision => ({
  paper: {
    id: `paper-${id}`,
    workspaceId: "ws",
    title: "Minimum wage",
    role: "manuscript",
    currentRevisionId: id,
    createdAt: capturedAt,
    updatedAt: capturedAt,
  },
  revision: {
    id,
    paperId: `paper-${id}`,
    inputKind: "file",
    entrypoint: "/research/paper.tex",
    dependencyManifest: {},
    contentHash: `hash-${id}`,
    textReference: null,
    compiledArtifactId: null,
    extraction: {},
    captureComplete: true,
    capturedAt,
  },
});
const withManuscript = (capturedAt = "2026-09-20T10:00:00Z") => {
  const data = home({ papers: [paper("rev", capturedAt)] });
  data.settings.body.manuscriptRevisionId = "rev";
  return data;
};
const reviewRun = (patch: Partial<RunSummary> = {}): RunSummary => ({
  run_id: "run",
  created: "2026-09-10T10:00:00Z",
  input_name: "paper.tex",
  input_path: "/research/paper.tex",
  input_mode: "document",
  profile_id: "review",
  profile_name: "Paper review",
  provider: "claude",
  status: "done",
  duration_secs: 600,
  input_tokens: 0,
  output_tokens: 0,
  cached_input_tokens: 0,
  cache_write_input_tokens: 0,
  step_count: 4,
  artifact_count: 4,
  failed_steps: [],
  resumable: false,
  title: "Draft 7",
  tags: [],
  ...patch,
});
const issue = (
  id: string,
  status: ProjectIssue["status"],
  severity = "medium",
): ProjectIssue => ({
  id,
  title: `Issue ${id}`,
  severity,
  section: "",
  status,
  note: "",
  created: "",
  updated: "",
  decision_updated: "",
  occurrences: [],
});
const signals = (patch: Partial<ProjectSignals>): ProjectSignals => ({
  ...NO_SIGNALS,
  ...patch,
});
const row = (block: OverviewBlock | null, id: string) =>
  block?.rows.find((item) => item.id === id);

beforeEach(() => localStorage.clear());

describe("silence and single actions", () => {
  it("renders nothing for a project with nothing to derive", () => {
    const data = home();
    expect(draftBlock(data, NO_SIGNALS)).toBeNull();
    expect(syncBlock(data)).toBeNull();
    expect(roundBlock(NO_SIGNALS)).toBeNull();
    expect(
      sinceBlock(data, NO_SIGNALS, { since: null, baseline: null }),
    ).toBeNull();
    expect(isThinProject(data, null)).toBe(true);
  });

  it("is not thin once a folder or a paper exists", () => {
    const workspace = { root: "/research" } as never;
    expect(isThinProject(home(), workspace)).toBe(false);
    expect(isThinProject(withManuscript(), null)).toBe(false);
  });

  it("scopes review runs to the attached folder", () => {
    expect(underRoot("/research/paper.tex", "/research/")).toBe(true);
    expect(underRoot("/research-old/paper.tex", "/research")).toBe(false);
  });

  it("matches a dialog path to the canonical Windows root it sits under", () => {
    const root = String.raw`\\?\C:\Users\Mike\Paper`;
    expect(underRoot(String.raw`C:\Users\Mike\Paper\paper.pdf`, root)).toBe(
      true,
    );
    expect(underRoot(String.raw`c:\users\mike\paper\drafts\v2.tex`, root)).toBe(
      true,
    );
    expect(underRoot("C:/Users/Mike/Paper/paper.pdf", root + "\\")).toBe(true);
    expect(underRoot(String.raw`C:\Users\Mike\Paper-old\paper.pdf`, root)).toBe(
      false,
    );
    expect(underRoot(String.raw`D:\Users\Mike\Paper\paper.pdf`, root)).toBe(
      false,
    );
    const share = String.raw`\\?\UNC\lab\shared\Paper`;
    expect(underRoot(String.raw`\\lab\shared\Paper\paper.pdf`, share)).toBe(
      true,
    );
    expect(underRoot(String.raw`\\lab\other\Paper\paper.pdf`, share)).toBe(
      false,
    );
  });

  it("keeps POSIX paths case-sensitive", () => {
    expect(underRoot("/Research/paper.tex", "/research")).toBe(false);
  });
});

describe("state of the draft", () => {
  it("does not attach a newer slide build to the paper", () => {
    const block = draftBlock(
      withManuscript(),
      signals({
        builds: [
          {
            id: "slide-build",
            updatedAt: "2099-01-01",
            body: {
              recordType: "receipt",
              documentId: "slides",
              outcome: "completed",
              diagnostics: [],
            },
          },
        ] as never,
      }),
    );
    expect(row(block, "build")).toBeUndefined();
  });
  it("recognizes identical reimports by hash and does not count failed reviews as coverage", () => {
    const identity = {
      content_hash: "hash-rev",
      selection_key: "paper",
      lineage_id: "paper",
    };
    const data = withManuscript("2099-01-01T00:00:00Z");
    const exact = reviewRun({ input_identity: identity });
    expect(
      row(draftBlock(data, signals({ runs: [exact] })), "review")?.detail,
    ).toContain("Matches this saved version");
    expect(
      row(
        draftBlock(data, signals({ runs: [{ ...exact, status: "failed" }] })),
        "review",
      )?.text,
    ).toBe("No completed review matched to this saved version");
  });
  it("reports the manuscript and that it was never reviewed", () => {
    const block = draftBlock(withManuscript(), signals({ runs: [] }));
    expect(row(block, "manuscript")?.action).toEqual({
      kind: "document",
      label: "Open",
      revisionId: "rev",
    });
    expect(row(block, "review")).toMatchObject({
      text: "This saved version has not been reviewed",
      action: { kind: "review" },
    });
  });

  it("asks for a current-version choice when none was made", () => {
    const data = home({ papers: [paper("rev", "2026-09-20T10:00:00Z")] });
    expect(currentManuscript(data).chosen).toBe(false);
    expect(row(draftBlock(data, NO_SIGNALS), "manuscript")?.action).toEqual({
      kind: "tab",
      label: "Choose the manuscript",
      tab: "project-settings",
    });
  });

  it("does not infer review coverage from dates", () => {
    const block = draftBlock(
      withManuscript("2026-09-20T10:00:00Z"),
      signals({ runs: [reviewRun({ created: "2026-09-10T10:00:00Z" })] }),
    );
    expect(row(block, "review")).toMatchObject({
      text: "No completed review matched to this saved version",
      attention: true,
      action: { kind: "run" },
    });
  });

  it("links the latest report when it covers the current version", () => {
    const block = draftBlock(
      withManuscript("2026-09-01T10:00:00Z"),
      signals({
        runs: [
          reviewRun({ run_id: "old", created: "2026-09-05T10:00:00Z" }),
          reviewRun({
            run_id: "new",
            created: "2026-09-12T10:00:00Z",
            input_identity: {
              content_hash: "hash-rev",
              selection_key: "paper",
              lineage_id: "paper",
            },
          }),
        ],
      }),
    );
    expect(row(block, "review")?.action).toEqual({
      kind: "run",
      label: "Open report",
      runId: "new",
    });
  });

  it("counts outstanding findings and leads with regressions", () => {
    const block = draftBlock(
      withManuscript(),
      signals({
        ledgers: [
          {
            schema_version: 1,
            project_id: "collection",
            updated: "",
            warnings: [],
            issues: [
              issue("a", "open", "low"),
              issue("b", "regressed", "low"),
              issue("c", "open", "high"),
              issue("d", "addressed"),
              { ...issue("e", "open"), archived: true },
            ],
          },
        ],
      }),
    );
    const findings = row(block, "findings");
    expect(findings?.text).toBe("3 review findings outstanding, 1 regressed");
    expect(findings?.detail).toContain("1 addressed");
    expect(findings?.detail).toContain("most pressing: Issue b");
    expect(findings?.attention).toBe(true);
  });

  // The shape sync_project_issue_ledger returns with `overview: true`.
  const overviewRow = (
    title: string,
    status: ProjectIssue["status"],
    keys: string[],
    decided = "",
  ) => ({
    planned: status === "regressed" || Boolean(decided),
    title,
    status,
    severity: "low",
    occurrence_keys: keys,
    ...(decided ? { decision_updated: decided } : {}),
    has_note: false,
  });

  it("counts a finding kept in two lists once", () => {
    const block = draftBlock(
      withManuscript(),
      signals({
        ledgers: [
          {
            project_id: "folder",
            warnings: [],
            issues: [overviewRow("Issue a", "open", ["k1"], "2026-09-01")],
          },
          {
            project_id: "paper",
            warnings: [],
            issues: [
              overviewRow("Issue a", "open", ["k1", "k2"], "2026-09-01"),
              overviewRow("Issue b", "open", ["k3"], "2026-09-01"),
            ],
          },
        ],
      }),
    );
    expect(row(block, "findings")?.text).toBe("2 review findings outstanding");
  });

  it("counts a shared finding with its most recent decision, as the Revision list shows it", () => {
    const block = draftBlock(
      withManuscript(),
      signals({
        ledgers: [
          {
            project_id: "folder",
            warnings: [],
            issues: [overviewRow("Issue a", "open", ["k1"], "2026-09-01")],
          },
          {
            project_id: "paper",
            warnings: [],
            issues: [
              overviewRow("Issue a", "addressed", ["k1"], "2026-09-10"),
              overviewRow("Issue b", "open", ["k2"], "2026-09-01"),
            ],
          },
        ],
      }),
    );
    const findings = row(block, "findings");
    expect(findings?.text).toBe("1 review finding outstanding");
    expect(findings?.detail).toContain("1 addressed");
    expect(findings?.detail).toContain("most pressing: Issue b");
  });

  it("names only a finding on the revision list as most pressing", () => {
    const block = draftBlock(
      withManuscript(),
      signals({
        ledgers: [
          {
            project_id: "list",
            warnings: [],
            issues: [
              { ...issue("new", "open", "high"), planned: false },
              { ...issue("chosen", "open", "low"), planned: true },
            ],
          },
        ],
      }),
    );
    const findings = row(block, "findings");
    expect(findings?.text).toBe("1 review finding outstanding");
    expect(findings?.detail).toContain("most pressing: Issue chosen");
    expect(findings?.detail).not.toContain("Issue new");
  });

  it("offers the assistant a failed build with its diagnostics", () => {
    const block = draftBlock(
      withManuscript(),
      signals({
        builds: [
          {
            id: "receipt",
            workspaceId: "ws",
            kind: "build",
            revision: 1,
            updatedAt: "2026-09-21T10:00:00Z",
            body: {
              recordType: "receipt",
              documentId: "paper-rev",
              executionId: "exec",
              outcome: "failed",
              diagnostics: [
                {
                  severity: "error",
                  message: "Undefined control sequence",
                  path: "paper.tex",
                  line: 42,
                },
              ],
              pdf: null,
              mappingArtifactId: null,
              pageInspection: "",
              synchronization: "",
              sourceManifest: null,
            },
          },
        ],
      }),
    );
    const build = row(block, "build");
    expect(build?.text).toBe("The last build failed");
    expect(build?.action.kind).toBe("ask");
    expect(build?.action).toMatchObject({
      prompt: expect.stringContaining(
        "Undefined control sequence (paper.tex:42)",
      ),
    });
  });
});

describe("out of sync", () => {
  it("surfaces changed files and ignores retired claim and result-link state", () => {
    const data = withManuscript();
    data.workingCopyChanged = 2;
    data.ledger.staleClaims = ["claim"];
    const block = syncBlock(data);
    expect(block?.rows.map((item) => item.id)).toEqual(["working-copy"]);
    for (const item of block!.rows) expect(item.action.label).toBeTruthy();
  });

  it("notices an earlier version still marked current", () => {
    const data = home({ papers: [paper("new", "2026-09-20T10:00:00Z")] });
    data.settings.body.manuscriptRevisionId = "old";
    expect(row(syncBlock(data), "superseded")).toBeDefined();
  });

  it("does not report an earlier version when no primary is chosen but the reference is current", () => {
    const data = home({ papers: [paper("rev", "2026-09-20T10:00:00Z")] });
    data.settings.body.manuscriptRevisionId = "rev";
    data.settings.body.primaryDocumentId = null;
    expect(currentManuscript(data).superseded).toBe(false);
    expect(row(syncBlock(data), "superseded")).toBeUndefined();
  });
});

describe("revision round", () => {
  const response = (
    id: string,
    disposition: string,
    draft = "",
    resolvingCheck = "",
  ) =>
    ({
      id,
      body: {
        source: { kind: "report" },
        flags: [],
        decision: {
          number: id,
          disposition,
          draft,
          resolvingCheck,
          executionId: null,
        },
      },
    }) as never;

  it("appears only when review comments exist", () => {
    expect(roundBlock(signals({ responses: [] }))).toBeNull();
  });

  it("counts progress, undrafted replies, and unrun checks", () => {
    const block = roundBlock(
      signals({
        responses: [
          response("R1.1", "addressed", "Done"),
          response("R1.2", "open"),
          response(
            "R1.3",
            "investigating",
            "Draft",
            "Re-run with state trends",
          ),
          response("R2.1", "rejected"),
        ],
      }),
    );
    expect(row(block, "progress")).toMatchObject({
      text: "1 of 4 review comments addressed",
      detail: "1 in progress · 1 open · 1 rejected",
    });
    expect(row(block, "undrafted")).toMatchObject({
      text: "1 comment has no drafted reply",
      action: { kind: "ask", prompt: expect.stringContaining("R1.2") },
    });
    expect(row(block, "waiting")?.detail).toBe("Re-run with state trends");
  });
});

describe("visits", () => {
  const file = (path: string, hash: string) => ({
    path,
    hash,
    size: 1,
    status: "current",
    executable: false,
  });

  it("keeps one baseline for a whole visit and starts a new one after a gap", () => {
    const start = new Date("2026-09-01T09:00:00Z");
    expect(recordVisit("ws", start, [file("a.do", "1")])).toEqual({
      since: null,
      baseline: null,
    });
    const later = new Date(start.getTime() + 10 * 60_000);
    expect(recordVisit("ws", later, [file("a.do", "2")]).since).toBeNull();

    const next = new Date(later.getTime() + VISIT_GAP_MS + 1);
    const visit = recordVisit("ws", next, [file("a.do", "3")]);
    expect(visit.since).toBe(later.toISOString());
    expect(visit.baseline).toEqual({ "a.do": "2" });
    // Activity inside the new visit does not move its baseline.
    const again = recordVisit("ws", new Date(next.getTime() + 60_000), [
      file("a.do", "4"),
    ]);
    expect(again).toEqual(visit);
  });

  it("starts over from a corrupt marker", () => {
    localStorage.setItem("pipeline.project.visit.ws", "{not json");
    expect(recordVisit("ws", new Date(), null).since).toBeNull();
  });

  it("diffs changed, added, and removed files", () => {
    expect(diffFiles({ a: "1", b: "1" }, { a: "2", c: "1" })).toEqual({
      changed: ["a"],
      added: ["c"],
      removed: ["b"],
    });
  });

  it("lists what changed while the researcher was away", () => {
    const data = withManuscript("2026-09-02T08:00:00Z");
    data.inventory = {
      id: "inventory",
      workspaceId: "ws",
      kind: "inventory",
      revision: 1,
      updatedAt: "",
      body: {
        rootIdentity: "root",
        capturedAt: "",
        complete: true,
        warnings: [],
        files: [file("analysis/main.do", "new"), file("paper.tex", "same")],
      },
    };
    const block = sinceBlock(
      data,
      signals({
        runs: [
          reviewRun({ run_id: "before", created: "2026-08-30T10:00:00Z" }),
          reviewRun({ run_id: "after", created: "2026-09-01T23:00:00Z" }),
        ],
        automations: [
          {
            id: "task",
            revision: 1,
            name: "Re-review loop",
            state: "failed",
            reason: "Provider limit",
            createdAt: 0,
            updatedAt: Date.parse("2026-09-02T01:00:00Z") / 1000,
            dueAt: null,
            sessionId: "s",
            scheduleId: null,
          },
        ],
      }),
      {
        since: "2026-09-01T12:00:00Z",
        baseline: { "analysis/main.do": "old", "paper.tex": "same" },
      },
    );
    expect(block?.rows.map((item) => item.id)).toEqual([
      "file-analysis/main.do",
      "version-rev",
      "review-after",
      "automation-task",
    ]);
    expect(row(block, "file-analysis/main.do")?.action).toMatchObject({
      kind: "file",
      location: { path: "analysis/main.do" },
    });
    expect(row(block, "automation-task")).toMatchObject({
      text: "Automation failed: Re-review loop",
      attention: true,
      action: { kind: "automation", taskId: "task" },
    });
  });
});

describe("finished reviews", () => {
  const since = { since: "2026-08-31T00:00:00Z", baseline: null };
  const rows = (status: string) =>
    sinceBlock(
      home(),
      signals({
        runs: [reviewRun({ created: "2026-09-01T10:00:00Z", status })],
      }),
      since,
    )?.rows ?? [];

  it("flags only a review that did not finish", () => {
    expect(rows("done")[0].attention).toBe(false);
    expect(rows("degraded")[0]).toMatchObject({
      attention: false,
      detail: "Paper review · Finished",
    });
    expect(rows("partial")[0].attention).toBe(true);
  });

  it("does not call a running review finished", () => {
    expect(rows("running")).toEqual([]);
  });
});

describe("where you left off", () => {
  const session = (
    id: string,
    updatedAt: string,
    patch: Partial<WorkbenchSession> = {},
  ): WorkbenchSession => ({
    id,
    workspaceId: "ws",
    paperId: null,
    title: id,
    presetId: null,
    overrides: {},
    draft: "",
    revision: 1,
    archivedAt: null,
    createdAt: updatedAt,
    updatedAt,
    ...patch,
  });

  it("recalls the unsent draft and last request of the latest conversation", () => {
    const data = home({
      notes: [
        {
          id: "next",
          workspaceId: "ws",
          paperId: null,
          kind: "next_step",
          body: "Re-estimate with county trends",
          state: "accepted",
          origin: "user",
          pinned: false,
          revision: 1,
          createdAt: "",
          updatedAt: "2026-09-02",
        },
      ],
      executions: [
        { sessionId: "latest", outcome: "failed" },
        { sessionId: "latest", outcome: "completed" },
        { sessionId: "old", outcome: "completed" },
      ] as never,
    });
    const result = leftOff(
      data,
      [
        session("old", "2026-09-01"),
        session("latest", "2026-09-03", { draft: "  And the pre-trends?  " }),
        session("archived", "2026-09-09", { archivedAt: "2026-09-09" }),
        session("elsewhere", "2026-09-09", { workspaceId: "other" }),
      ],
      "ws",
      {
        sessionId: "latest",
        items: [
          { itemKind: "userMessage", payload: { text: "First" } },
          { itemKind: "agentMessage", payload: { text: "Answer" } },
          { itemKind: "userMessage", payload: { text: "Does Table 4 hold?" } },
        ] as never,
      },
      (item) => String(item.payload?.text ?? ""),
    );
    expect(result).toMatchObject({
      session: { id: "latest" },
      draft: "And the pre-trends?",
      lastAsk: "Does Table 4 hold?",
      runs: { total: 2, failed: 1 },
    });
  });

  it("finds the newest next step still kept, not one only suggested", () => {
    const step = (id: string, updatedAt: string, patch = {}) => ({
      id,
      kind: "next_step",
      body: id,
      state: "accepted",
      updatedAt,
      ...patch,
    });
    const notes = [
      step("older", "2026-09-01"),
      step("newest", "2026-09-04"),
      step("suggested", "2026-09-08", { state: "proposed" }),
      step("done", "2026-09-08", { state: "retired" }),
      step("decision", "2026-09-08", { kind: "decision" }),
    ] as never;
    expect(savedNextStep(home({ notes }))?.id).toBe("newest");
    expect(savedNextStep(home({ notes: [] }))).toBeUndefined();
  });

  it("is absent without a conversation", () => {
    expect(leftOff(home(), [], "ws", null, () => "")).toBeNull();
  });
});

describe("brief", () => {
  it("never puts a proposed note in the brief", () => {
    const data = home({
      notes: [
        {
          id: "proposed",
          workspaceId: "ws",
          paperId: null,
          kind: "question",
          body: "Unaccepted",
          state: "proposed",
          origin: "assistant",
          pinned: true,
          revision: 1,
          createdAt: "",
          updatedAt: "",
        },
      ],
    });
    data.settings.body.briefNoteIds = ["proposed"];
    expect(briefNotes(data)).toEqual([]);
  });
});

describe("repository", () => {
  const now = new Date("2026-10-01T12:00:00Z");
  const repository = (
    patch: Partial<RepositoryStatus> = {},
  ): RepositoryStatus => ({
    branch: "main",
    head: "1111111",
    upstream: "origin/main",
    ahead: 0,
    behind: 0,
    fetchedAt: "2026-10-01T11:00:00Z",
    changed: 0,
    untracked: 0,
    conflicts: 0,
    changedPaths: [],
    remote: {
      name: "origin",
      host: "github.com",
      owner: "mdroste",
      repo: "minwage",
      webUrl: "https://github.com/mdroste/minwage",
    },
    commits: [
      {
        sha: "1111111",
        author: "Ada Author",
        date: "2026-09-30T09:00:00Z",
        subject: "Tighten the introduction",
      },
    ],
    incoming: [],
    ...patch,
  });

  it("is absent when the folder is not a repository", () => {
    expect(repositoryBlock(NO_SIGNALS, now)).toBeNull();
  });

  it("says only where the repository lives when everything is committed and current", () => {
    const block = repositoryBlock(signals({ repository: repository() }), now);
    expect(block?.rows.map((item) => item.id)).toEqual(["identity"]);
    expect(row(block, "identity")).toMatchObject({
      text: "mdroste/minwage",
      action: { kind: "link", url: "https://github.com/mdroste/minwage" },
    });
  });

  it("names a remote whose address shows no host by its Git name", () => {
    const block = repositoryBlock(
      signals({
        repository: repository({
          behind: 1,
          remote: {
            name: "origin",
            host: "",
            owner: "",
            repo: "",
            webUrl: null,
          },
        }),
      }),
      now,
    );
    expect(row(block, "identity")).toMatchObject({ text: "Remote origin" });
    expect(row(block, "incoming")?.text).toContain("on the remote");
  });

  it("reports uncommitted work, coauthor commits, and unpushed commits", () => {
    const block = repositoryBlock(
      signals({
        repository: repository({
          changed: 2,
          untracked: 1,
          changedPaths: ["paper/main.tex", "analysis/tables.do"],
          ahead: 1,
          behind: 2,
          upstream: "origin/feature/robustness",
          incoming: [
            {
              sha: "2",
              author: "Sam Lee",
              date: "2026-09-30T10:00:00Z",
              subject: "Add commuting-zone clusters",
            },
            {
              sha: "3",
              author: "Jane Doe",
              date: "2026-09-30T08:00:00Z",
              subject: "Fix Table 3",
            },
          ],
        }),
      }),
      now,
    );
    expect(row(block, "uncommitted")).toMatchObject({
      text: "2 uncommitted changes, 1 untracked file",
      detail: "paper/main.tex, analysis/tables.do",
    });
    expect(row(block, "incoming")).toMatchObject({
      text: "2 new commits on GitHub by Sam Lee and Jane Doe",
      attention: true,
      action: {
        kind: "link",
        url: "https://github.com/mdroste/minwage/compare/1111111...feature/robustness",
      },
    });
    expect(row(block, "remote")).toMatchObject({
      text: "1 commit not pushed to GitHub",
      action: { kind: "fetch", label: "Check GitHub" },
    });
  });

  it("offers a check when the remote has not been looked at for a day", () => {
    const stale = repositoryBlock(
      signals({
        repository: repository({ fetchedAt: "2026-09-28T11:00:00Z" }),
      }),
      now,
    );
    expect(row(stale, "remote")?.action).toEqual({
      kind: "fetch",
      label: "Check GitHub",
    });
    const never = repositoryBlock(
      signals({ repository: repository({ fetchedAt: null }) }),
      now,
    );
    expect(row(never, "remote")?.text).toBe(
      "GitHub has not been checked for new commits",
    );
  });

  it("names other hosts without inventing links to them", () => {
    const block = repositoryBlock(
      signals({
        repository: repository({
          behind: 1,
          remote: {
            name: "origin",
            host: "git.overleaf.com",
            owner: "",
            repo: "64f0c0ffee",
            webUrl: null,
          },
        }),
      }),
      now,
    );
    expect(row(block, "identity")?.action.kind).toBe("tab");
    expect(row(block, "incoming")).toMatchObject({
      text: "1 new commit on Overleaf",
      action: { kind: "fetch" },
    });
  });

  it("lists commits made since the last visit", () => {
    const block = sinceBlock(home(), signals({ repository: repository() }), {
      since: "2026-09-29T00:00:00Z",
      baseline: null,
    });
    expect(row(block, "commits")).toMatchObject({
      text: "1 commit by Ada Author",
      detail: "Tighten the introduction",
      action: {
        kind: "link",
        url: "https://github.com/mdroste/minwage/commit/1111111",
      },
    });
    expect(
      sinceBlock(home(), signals({ repository: repository() }), {
        since: "2026-09-30T12:00:00Z",
        baseline: null,
      }),
    ).toBeNull();
  });
});

describe("arranging attention", () => {
  const rows = (ids: string[]) =>
    ids.map((id) => ({
      id,
      text: id,
      lane: "next" as const,
      action: { kind: "review" as const, label: "Open" },
    }));
  const blocks = () => [
    {
      id: "draft" as const,
      title: "The paper",
      rows: rows(["build", "findings", "review"]),
    },
    {
      id: "round" as const,
      title: "Revision round",
      rows: rows(["progress", "undrafted"]),
    },
  ];
  const ids = (block: { rows: { id: string }[] } | null) =>
    block?.rows.map((item) => item.id) ?? null;

  it("keeps blockers first and excludes progress statements", () => {
    const arranged = arrangeOverview(home(), blocks());
    expect(arranged.next).toBeNull();
    expect(ids(arranged.needs)).toEqual([
      "build",
      "findings",
      "review",
      "undrafted",
    ]);
    expect(arranged.blocks.map(ids)).toEqual([["progress"]]);
  });

  it("gathers everything waiting on the researcher in one list", () => {
    const data = home();
    data.applications = [{ body: { state: "recovery_required" } }] as never;
    data.changes = [
      {
        id: "edit",
        revision: 1,
        body: {
          state: "review",
          instruction: "Tighten the introduction",
          base: {},
          proposed: { "paper.tex": { hash: "new", executable: false } },
        },
      },
      {
        id: "unchanged",
        body: {
          state: "review",
          instruction: "Changed nothing",
          base: { "paper.tex": { hash: "same", executable: false } },
          proposed: { "paper.tex": { hash: "same", executable: false } },
        },
      },
      { body: { state: "isolated", instruction: "Not ready" } },
    ] as never;
    const arranged = arrangeOverview(data, [syncBlock(data)!]);
    expect(ids(arranged.needs)).toEqual(["recovery", "edit-edit"]);
    expect(arranged.needs?.rows[1].text).toBe("Tighten the introduction");
    expect(arranged.blocks).toEqual([]);
    expect(arrangeOverview(home(), []).needs).toBeNull();
  });
});

it("does not treat slide decks as the main paper", () => {
  const deck = paper("slides", "2026-11-16T12:00:00Z");
  deck.paper.documentType = "slides";
  deck.paper.role = "other";
  const data = home({ papers: [deck] });
  data.settings.body.manuscriptRevisionId = "slides";
  expect(currentManuscript(data).paper).toBeNull();
});

it("follows a primary document's latest capture without changing its reference version", () => {
  const first = paper("new", "2026-11-23T12:00:00Z");
  const other = paper("other", "2026-11-23T13:00:00Z");
  const data = home({ papers: [other, first] });
  data.settings.body.primaryDocumentId = first.paper.id;
  data.settings.body.manuscriptRevisionId = "historical-reference";
  expect(currentManuscript(data)).toEqual({
    paper: first,
    chosen: true,
    superseded: false,
  });
  expect(data.settings.body.manuscriptRevisionId).toBe("historical-reference");
  data.papers = [other];
  expect(currentManuscript(data).paper).toBeNull();
});
