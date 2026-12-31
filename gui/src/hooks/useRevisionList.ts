// Project Reviews and a report opened in its project share one saved list.
// A route alone is never sufficient to associate a report with a project.
// Every open copy of the list applies a saved decision at once, and a copy
// kept hidden beside the Editor reloads when it is shown again.
import { folderRoots } from "../lib/projectFolders";
import { useEffect, useMemo, useRef, useState } from "react";
import { reviewCollectionClient } from "../lib/reviewCollectionClient";
import { reviewHistoryClient } from "../lib/reviewHistoryClient";
import type { ProjectIssueLedger } from "../lib/reviewCollectionTypes";
import type { RunSummary } from "../lib/reviewTypes";
import {
  reviewDocumentId,
  reviewsForProject,
  type ProjectReviewLink,
} from "../lib/project-overview/projectPaths";
import {
  oncePerFinding,
  preferredRevision,
  revisionDraft,
  revisionGroups,
  revisionKey,
  type Revision,
} from "../lib/project-overview/revisions";
import {
  listProjectReviewLinks,
  releaseClient,
} from "../lib/workbench/releaseClient";
import { workspaceClient } from "../lib/workbench/workspaceClient";
import { conversationClient } from "../lib/workbench/conversationClient";
import { newOperation } from "../lib/workspaceSessionState";
import { appEvents } from "../lib/appEvents";
import { router } from "../lib/router";
import { useUnsavedText } from "../lib/unsavedText";
import { workbenchErrorMessage } from "../lib/workbenchError";
import useReopenCount from "./useReopenCount";

interface Scope {
  workspaceId?: string;
  /** Names the list shared by folder reviews. */
  projectName?: string;
  disabled?: boolean;
  /** False while the list is kept hidden; it reloads when shown again. */
  active?: boolean;
  root?: string | null;
  reportId?: string;
  onChanged?: () => void;
}
interface Data {
  key: string;
  workspaceId?: string;
  runs: RunSummary[];
  /** Every report still in history, also those outside this project. */
  history: Set<string>;
  links: ProjectReviewLink[];
  ledgers: ProjectIssueLedger[];
  /** Each list's saved document; empty for the list of folder reviews. */
  documents: Map<string, string>;
  /** Lists that could not take newly finished reviews. */
  warnings: string[];
  /** True until the lists have synced with their reviews. */
  loading: boolean;
}

const withLedger = (old: Data | undefined, ledger: ProjectIssueLedger) =>
  old?.ledgers.some((item) => item.project_id === ledger.project_id)
    ? {
        ...old,
        ledgers: old.ledgers.map((item) =>
          item.project_id === ledger.project_id ? ledger : item,
        ),
      }
    : old;

export default function useRevisionList({
  workspaceId,
  projectName,
  root,
  reportId,
  onChanged,
  disabled,
  active = true,
}: Scope) {
  const key = JSON.stringify([workspaceId, root, reportId]);
  const [snapshot, setSnapshot] = useState<Data>();
  const data = snapshot?.key === key ? snapshot : undefined;
  const [error, setError] = useState("");
  const [retry, setRetry] = useState(0);
  const [busy, setBusy] = useState(false);
  // Unsaved revision notes survive a filter or document switch.
  const [drafts, setDrafts] = useState<{
    key: string;
    values: Record<string, string>;
  }>({ key, values: {} });
  const draftValues = drafts.key === key ? drafts.values : {};
  const reopened = useReopenCount(active);
  // Only a new list takes the name, so a later name never reloads the list.
  const nameRef = useRef(projectName);
  nameRef.current = projectName;
  useEffect(() => {
    if (disabled) return;
    let stale = false;
    setError("");
    setSnapshot((old) => (old?.key === key ? old : undefined));
    async function load() {
      const all = await reviewHistoryClient.list();
      let projectId = workspaceId;
      let folder = root;
      let name = nameRef.current;
      if (reportId) {
        const run = all.find((run) => run.run_id === reportId);
        if (!run) return;
        const handoff = run.input_identity?.review_handoff_id;
        if (!projectId && handoff)
          projectId = (await releaseClient.reviewProject(handoff)) ?? undefined;
        if (!projectId) return;
        const project = await workspaceClient.getWorkspace(projectId);
        if (project.archivedAt) return;
        folder = project.root;
        name = project.name;
      }
      const links = projectId ? await listProjectReviewLinks(projectId) : [];
      const roots = projectId
        ? await folderRoots(projectId, folder ?? null)
        : (folder ?? null);
      const runs = reviewsForProject(all, roots, links);
      if (stale || (reportId && !runs.some((run) => run.run_id === reportId)))
        return;
      const history = new Set(all.map((run) => run.run_id));
      const base: Data = {
        key,
        workspaceId: projectId,
        runs,
        history,
        links,
        ledgers: [],
        documents: new Map(),
        warnings: [],
        loading: true,
      };
      // A reload keeps the current list on screen until the new one is ready.
      setSnapshot((old) => (old?.key === key && !old.loading ? old : base));
      const collections = await reviewCollectionClient.list();
      if (stale) return;
      const groups = await revisionGroups({
        workspaceId: projectId,
        projectName: name,
        runs,
        history,
        links,
        collections: collections.projects,
      });
      const ledgers: ProjectIssueLedger[] = [];
      for (const group of groups.collections) {
        if (stale) return;
        if (reportId && !group.run_ids.includes(reportId)) continue;
        ledgers.push(
          await reviewCollectionClient.syncLedger({ projectId: group.id }),
        );
      }
      if (!stale)
        setSnapshot({
          ...base,
          ledgers,
          documents: new Map(
            groups.collections.map((list) => [
              list.id,
              list.revision_list?.document_id ?? "",
            ]),
          ),
          warnings: groups.warnings,
          loading: false,
        });
    }
    void load().catch((e) => {
      if (stale) return;
      setError(workbenchErrorMessage(e));
      setSnapshot((old) =>
        old?.key === key ? { ...old, loading: false } : old,
      );
    });
    return () => {
      stale = true;
    };
  }, [key, workspaceId, root, reportId, retry, disabled, reopened]);
  useEffect(
    () =>
      appEvents.on("revision-list-changed", ({ ledger }) =>
        setSnapshot((old) => withLedger(old, ledger)),
      ),
    [],
  );

  const items = useMemo(() => {
    if (!data) return [];
    const byId = new Map(
      data.runs.map((run) => [run.run_id, reviewDocumentId(run, data.links)]),
    );
    const found: Revision[] = [];
    for (const ledger of data.ledgers) {
      for (const issue of ledger.issues) {
        if (issue.archived) continue;
        // Opens from the latest of the project's reports. Reports moved to
        // Trash stay on the card but cannot be opened. A finding stays even
        // when all its reports are in Trash, as the Overview counts it, and
        // belongs to its list's document; the ledger archives it once Trash
        // deletes them or they can no longer be read.
        const source = reportId
          ? issue.occurrences.find((o) => o.run_id === reportId)
          : ([...issue.occurrences].reverse().find((o) => byId.has(o.run_id)) ??
            issue.occurrences.at(-1));
        if (!source) continue;
        found.push({
          group: ledger.project_id,
          issue,
          source,
          paperId: byId.has(source.run_id)
            ? (byId.get(source.run_id) ?? null)
            : data.documents.get(ledger.project_id) || null,
        });
      }
    }
    return oncePerFinding(
      found,
      ({ issue }) => issue.occurrences.map((o) => o.key),
      preferredRevision,
    );
  }, [data, reportId]);
  // A typed note differs from the saved one, which is also when Save note is on.
  useUnsavedText(
    "finding's note",
    items.some((item) => {
      const draft = draftValues[revisionKey(item)];
      return draft !== undefined && draft !== item.issue.note;
    }),
  );
  const perform = async (action: () => Promise<void>) => {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      await action();
    } catch (error) {
      setError(workbenchErrorMessage(error));
    } finally {
      setBusy(false);
    }
  };
  const setDraft = (item: Revision, value?: string) =>
    setDrafts((old) => {
      const values = old.key === key ? { ...old.values } : {};
      if (value === undefined) delete values[revisionKey(item)];
      else values[revisionKey(item)] = value;
      return { key, values };
    });
  const update = (item: Revision, status: string, note = item.issue.note) =>
    perform(async () => {
      const next = await reviewCollectionClient.updateIssue({
        projectId: item.group,
        issueId: item.issue.id,
        status,
        note,
        expectedUpdated: item.issue.updated,
      });
      setSnapshot((old) => (old?.key === key ? withLedger(old, next) : old));
      if (draftValues[revisionKey(item)] === note) setDraft(item);
      appEvents.emit("revision-list-changed", { ledger: next });
      onChanged?.();
    });
  const start = (selected: Revision[], discuss = false) =>
    perform(async () => {
      if (!data?.workspaceId || !selected.length) return;
      const draft = revisionDraft(selected, discuss);
      const paperId = selected[0].paperId;
      const { record } = await conversationClient.createSession({
        workspaceId: data.workspaceId,
        title: "New conversation",
        operationId: newOperation("revision-chat"),
      });
      await conversationClient.updateSession({
        sessionId: record.id,
        expectedRevision: record.revision,
        operationId: newOperation("revision-draft"),
        draft,
        overrides: {
          ...record.overrides,
          mode: discuss ? "inspect" : "edit",
          ...(!discuss ? { fileMode: "review" } : {}),
        },
        ...(paperId && selected.every((item) => item.paperId === paperId)
          ? { paperId }
          : {}),
      });
      appEvents.emit("conversations-changed", {});
      await router.navigate({
        page: "workspace",
        projectId: data.workspaceId,
        sessionId: record.id,
        surface: "chat",
      });
    });
  return {
    data,
    items,
    error,
    busy,
    update,
    start,
    drafts: draftValues,
    setDraft,
    refresh: () => setRetry((n) => n + 1),
  };
}

export type RevisionListState = ReturnType<typeof useRevisionList>;
