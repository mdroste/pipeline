import { invoke } from "@tauri-apps/api/core";
import type { CheckPolicy } from "./studioTypes";
export type { CheckPolicy } from "./studioTypes";
import type { DeskRecord } from "./deskClient";
import type { ProjectRecord, ResearchTask } from "./projectClient";

/** A check on a pull request, as GitHub reports it: a check run has a name and
 * a conclusion, an older commit status has a context and a state. */
export interface PullRequestCheck {
  name?: string;
  context?: string;
  status?: string;
  conclusion?: string;
  state?: string;
  detailsUrl?: string;
  targetUrl?: string;
}

export interface GitHubSnapshot {
  repository: string;
  branch: string;
  head: string;
  checkedAt: string;
  scope: string;
  checksError?: string | null;
  issuesError?: string | null;
  issues?: {
    id: string;
    number: number;
    title: string;
    body: string;
    url: string;
  }[];
  pullRequests: {
    number: number;
    title: string;
    url: string;
    state: string;
    isDraft: boolean;
    headRefOid: string;
    baseRefName: string;
    headRefName: string;
    /** Null when GitHub has none for the pull request. */
    statusCheckRollup: PullRequestCheck[] | null;
    comments: {
      id: string;
      body: string;
      url: string;
      createdAt: string;
      author?: { login: string };
    }[];
  }[];
  runs: {
    id: number;
    name: string;
    head_sha: string;
    status: string;
    conclusion: string | null;
    html_url: string;
    artifacts_url: string;
  }[];
}
/** A Zotero item as the Dashboard's Reading queue lists it. */
export interface ZoteroItem {
  key: string;
  title: string;
  authors: string;
  year: string;
  added: string;
  doi: string | null;
  url: string | null;
}
/** A paper waiting in a project's reading inbox. */
export interface QueuedReading {
  id: string;
  workspaceId: string;
  title: string;
  provider: string;
  retrievedAt: string | null;
  url: string | null;
}

export interface ZoteroImport {
  path: string;
  /** Citation keys added to the file. */
  added: string[];
  /** Keys of references the file already had. */
  present: string[];
}

export const projectIntegrations = {
  /** Items added most recently to the Zotero library or a collection. */
  zoteroRecent: (collection: string | null, limit: number) =>
    invoke<ZoteroItem[]>("workbench_zotero_recent", { collection, limit }),
  readingQueue: (workspaceIds: string[], limit: number) =>
    invoke<QueuedReading[]>("workbench_reading_queue", {
      workspaceIds,
      limit,
    }),
  readingState: (workspaceId: string, id: string, state: "read" | "excluded") =>
    invoke<DeskRecord>("workbench_reading_state", {
      workspaceId,
      id,
      state,
      operationId: `reading-${crypto.randomUUID()}`,
    }),
  saveCheckPolicy: (
    workspaceId: string,
    expectedRevision: number,
    policy: CheckPolicy,
  ) =>
    invoke<ProjectRecord<CheckPolicy>>("workbench_check_policy", {
      workspaceId,
      expectedRevision,
      policy,
    }),
  runCheck: (workspaceId: string) =>
    invoke("workbench_check_run", { workspaceId }),
  captureSubmission: (
    workspaceId: string,
    request: {
      title: string;
      handoff: string;
      files: Record<string, string>;
      revisions: string[];
      records: { id: string; kind: string; revision: number }[];
      executions: string[];
      operationId: string;
    },
  ) =>
    invoke<DeskRecord<SubmissionSnapshot>>("workbench_submission_capture", {
      workspaceId,
      request,
    }),
  exportSubmission: (
    workspaceId: string,
    id: string,
    expectedHash: string,
    path: string,
  ) =>
    invoke("workbench_submission_export", {
      workspaceId,
      id,
      expectedHash,
      path,
    }),
  citations: (
    workspaceId: string,
    request: {
      bibliographies: string[];
      sourcePath: string | null;
      sourceText?: string | null;
      checkpointId: string | null;
    },
  ) => invoke<CitationIndex>("workbench_citations", { workspaceId, request }),
  zotero: (
    collection: string | null,
    start = 0,
    expectedServer: string | null = null,
  ) =>
    invoke<ZoteroPreview>("workbench_zotero_preview", {
      collection,
      start,
      expectedServer,
    }),
  /** Adds the items to the end of a `.bib` file, as an edit with an undo. */
  importZotero: (args: {
    workspaceId: string;
    checkpointId: string | null;
    path: string;
    serverId: string | null;
    items: string[];
  }) => invoke<ZoteroImport>("workbench_zotero_import", args),
  github: (workspaceId: string) =>
    invoke<DeskRecord<GitHubSnapshot>>("workbench_github_inspect", {
      workspaceId,
    }),
  draftPullRequest: (
    workspaceId: string,
    request: {
      expectedHead: string;
      expectedRepository: string;
      title: string;
      body: string;
      base: string;
    },
  ) => invoke<string>("workbench_github_draft", { workspaceId, request }),
  importGitHubComment: (
    workspaceId: string,
    snapshotId: string,
    commentId: string,
  ) =>
    invoke<ProjectRecord<ResearchTask>>("workbench_github_comment", {
      workspaceId,
      snapshotId,
      commentId,
    }),
};
export interface CitationEntry {
  key: string;
  title: string | null;
  author: string | null;
  year: string | null;
  doi: string | null;
  url: string | null;
  path: string;
  line: number;
  warnings: string[];
}
export interface CitationIndex {
  entries: CitationEntry[];
  versions: Record<string, string>;
  sourceHash: string;
  citations: string[];
  missing: string[];
  /** How much of the source's citations could be read. */
  checked: "all" | "some" | "none";
  warnings: string[];
  coverage: string;
}
export interface ZoteroPreview {
  serverId: string | null;
  collection: string;
  start: number;
  hasMore: boolean;
  items: {
    key: string;
    version?: number;
    data: { name?: string; title?: string; itemType?: string };
  }[];
}
export interface SubmissionSnapshot {
  handoff: string;
  capturedAt: string;
  revisions: string[];
  files: {
    path: string;
    hash: string;
    size: number;
    origin: Record<string, unknown>;
  }[];
}
