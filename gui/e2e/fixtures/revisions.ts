// Sample referee responses and immutable report links for app-full.html.
import type { ProjectRecord } from "../../src/lib/projectClient";
import type {
  ResponseRecord,
  ResponseDecision,
} from "../../src/lib/studioClient";
import { finishedReport, reviewRuns } from "./finishedReview";

const comments: Record<string, string> = {
  "R1.1": "Report the event-study leads and show the confidence intervals.",
  "R1.2": "Clarify how the standard errors in Table 3 are clustered.",
  "R1.3": "Test whether the results depend on population weights.",
  "R2.1":
    "Please show whether the inference changes when the standard errors are clustered by commuting zone.",
  "R2.2": "Report the joint test of the pre-treatment coefficients in Table 4.",
  "R2.3": "Consider adding a second event window to the appendix.",
};
export function responseFixture(workspaceId: string, updatedAt: string) {
  const response = (
    number: string,
    disposition: string,
    draft = "",
    resolvingCheck = "",
  ) => ({
    id: "resp-" + number,
    workspaceId,
    updatedAt,
    revision: 1,
    kind: "response",
    body: {
      source: {
        kind: "report",
        revisionId: "rev-ref2",
        comment: {
          number,
          text: comments[number],
          start: 0,
          end: comments[number].length,
        },
      },
      flags: draft ? [] : ["Response draft is empty"],
      decision: {
        number,
        category: "missing_robustness",
        severity: "medium",
        disposition,
        intendedResponse: "",
        taskId: null,
        manuscriptRevisionId: null,
        applicationId: null,
        executionId: null,
        evidenceAnchorIds: [],
        draft,
        rationale: "",
        disputedPremise: "",
        counterargument: "",
        resolvingCheck,
        reportsAnalysisAdded: false,
      },
    },
  });
  const records: ProjectRecord<ResponseRecord>[] = [
    response("R1.1", "addressed", "We now report the event-study leads."),
    response("R1.2", "addressed", "Clustering is at the commuting-zone level."),
    response(
      "R1.3",
      "investigating",
      "We agree and are re-estimating.",
      "Re-run Table 4 with commuting-zone clusters",
    ),
    response("R2.1", "open"),
    response("R2.2", "open"),
    response("R2.3", "deferred", "Outside the scope of this revision."),
  ];
  return {
    records,
    commands: {
      workbench_studio_mutate: ({
        request,
      }: {
        request: {
          action: string;
          id: string;
          response: ResponseDecision;
          expectedRevision: number;
        };
      }) => {
        const row = records.find((r) => r.id === request.id);
        if (
          request.action !== "saveResponse" ||
          !row ||
          row.revision !== request.expectedRevision
        )
          throw new Error("No matching sample response.");
        row.body.decision = request.response;
        row.body.flags = request.response.draft
          ? []
          : ["Response draft is empty"];
        row.revision++;
        return row;
      },
      workbench_response_export: ({
        selected,
        format,
      }: {
        selected: string[];
        format: string;
      }) => {
        const replies = records.filter((r) => selected.includes(r.id));
        const warnings = replies.flatMap((r) => r.body.flags);
        return {
          format,
          warnings,
          draft: !!warnings.length,
          assessment: "Links checked against the saved replies.",
          text: replies
            .map(({ body: { decision } }) =>
              [decision.number, comments[decision.number], decision.draft].join(
                "\n\n",
              ),
            )
            .join("\n\n"),
        };
      },
      workbench_report_preview: {
        paragraphs: 6,
        comments: Object.entries(comments).map(([number, text], i) => ({
          number,
          text,
          start: i * 200,
          end: i * 200 + text.length,
        })),
      },
    },
  };
}
// Optional project data for reviewing a proposal without touching a real folder.
export function revisionFixture(
  commandData: Record<string, unknown>,
  workspaceId: string,
  now: string,
) {
  const projectHome = commandData.workbench_project_home as {
    papers: Array<{ paper: object; revision: object }>;
  };
  const manuscript = projectHome.papers[0];
  const file = (path: string, hash: string) => ({
    path,
    hash,
    size: 2048,
    status: "current",
    executable: false,
  });
  const files = ["analysis/event_study.do", "paper/main.tex"];
  const snapshots: Record<string, string> = {
    base0:
      "use county_pairs, clear\nxtset pair year\nxtreg employment wage i.year, fe vce(cluster pair)\nestimates store baseline",
    new0: "use county_pairs, clear\nxtset pair year\nxtreg employment wage i.year, fe vce(cluster pair)\nestimates store baseline\nxtreg employment wage i.year, fe vce(cluster commuting_zone)\nestimates store robustness",
    base1: "Standard errors are clustered by county pair.",
    new1: "Standard errors are clustered by county pair. Table 4 also reports estimates clustered by commuting zone.",
  };
  const versions = (key: string) =>
    Object.fromEntries(files.map((path, i) => [path, file(path, key + i)]));
  const sampleReport = {
    paper: {
      ...manuscript.paper,
      id: "report",
      role: "other",
      title: "Referee reports · Round 2",
      currentRevisionId: "rev-ref2",
    },
    revision: {
      ...manuscript.revision,
      id: "rev-ref2",
      paperId: "report",
      inputKind: "text",
    },
  };
  commandData.workbench_project_home = {
    ...projectHome,
    papers: [...projectHome.papers, sampleReport],
    fileAcceptance: true,
    changes: [
      {
        id: "check-1",
        workspaceId,
        updatedAt: now,
        revision: 1,
        kind: "checkpoint",
        body: {
          taskId: "task-1",
          backend: "copy",
          state: "review",
          rootIdentity: "root",
          taskRoot: "/sample/copy",
          taskRootIdentity: "copy",
          base: versions("base"),
          proposed: versions("new"),
          instruction: "Check inference with commuting-zone clusters",
          git: null,
          limitations: [],
          checkedExecutionIds: [],
          capturedAt: now,
        },
      },
    ],
  };
  commandData.workbench_snapshot_preview = ({ hash }: { hash: string }) => ({
    hash,
    text: snapshots[hash],
    size: snapshots[hash]?.length,
    imageUrl: null,
  });
  const group = commandData.sync_project_issue_ledger as {
    issues: Array<{ occurrences: Record<string, unknown>[] }>;
  };
  const base = group.issues[0];
  for (const item of finishedReport.products!.findings!.findings.slice(1)) {
    group.issues.push({
      ...base,
      id: item.id,
      title: item.title,
      severity: item.priority,
      section: item.category,
      decision_updated: item.id === "f4" ? "" : now,
      occurrences: [
        {
          ...base.occurrences[0],
          key: item.id,
          issue_id: item.id,
          title: item.title,
          body: item.body,
          section: item.category,
          severity: item.priority,
          evidence: item.evidence,
        },
      ],
    } as typeof base);
  }
  const collections = commandData.list_projects as {
    projects: Record<string, unknown>[];
  };
  collections.projects.push({
    ...collections.projects[0],
    id: "revisions",
    revision_list: { workspace_id: workspaceId },
    run_ids: reviewRuns.map((r) => r.run_id),
  });
}
