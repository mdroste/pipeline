// Overview subscribes to this single data owner. Display preferences never
// enter the project stamps or the lifetimes of native reads.
import {
  workingDocuments,
  workingSourceResolver,
} from "../../../lib/project-overview/documents";
import { documentType } from "../../../lib/documentTypes";
import { isBehind, exhibitName } from "../../../lib/project-map/derive";
import { useProjectEnvironment } from "../../../lib/projectEnvironment";
import { useEffect, useMemo, useState } from "react";
import type {
  TranscriptItem,
  WorkbenchSession,
} from "../../../lib/workbench/sessionTypes";
import type { ContextItem } from "../../../lib/deskClient";

import { attentionRows } from "../../../lib/project-overview/arrange";
import {
  loadAttentionPreferences,
  saveAttentionPreferences,
  deferred,
  orderAttention,
  type AttentionPreferences,
} from "../../../lib/project-overview/attention";
import {
  briefNotes,
  leftOff,
  projectSessions,
  savedNextStep,
} from "../../../lib/project-overview/conversations";
import {
  draftBlock,
  isThinProject,
} from "../../../lib/project-overview/manuscript";
import {
  markActivitySeen,
  type Visit,
} from "../../../lib/project-overview/visits";
import {
  recentWork,
  type RecentWork,
} from "../../../lib/project-overview/continuation";
import { repositoryBlock } from "../../../lib/project-overview/repository";
import {
  pickUpTiles,
  type PickUpTile,
} from "../../../lib/project-overview/pickup";
import { roundBlock, syncBlock } from "../../../lib/project-overview/review";
import { sinceBlock } from "../../../lib/project-overview/since";
import { catchUpInput } from "../../../lib/project-overview/catchupInput";
import { catchUp } from "../../../lib/project-map/catchup";
import {
  projectMapStamp,
  projectSignalsStamp,
} from "../../../lib/project-overview/stamp";
import type {
  OverviewAction,
  OverviewBlock,
} from "../../../lib/project-overview/types";
import useProjectSignals from "../../../hooks/useProjectSignals";
import useProjectFolders from "../../../hooks/useProjectFolders";
import useProjectMap from "../../../hooks/useProjectMap";
import useProjectSince from "../../../hooks/useProjectSince";
import useWatchedChecks from "../../../hooks/useWatchedChecks";
import { theoryRows } from "../../../lib/project-map/theory";
import { responseCoverage } from "../../../lib/project-map/responses";
import { payloadText } from "../../../lib/workspaceTranscript";
import type { SurfaceApi } from "../shared";
export interface OverviewProps extends SurfaceApi {
  sessions: WorkbenchSession[];
  active?: boolean;
  transcript?: { sessionId: string; items: TranscriptItem[] } | null;
  onResume: (id: string) => void;
  onStartConversation: () => void;
  onAsk: (prompt: string, context?: ContextItem[]) => void;
  onAllProjects?: () => void;
  onOpenDocument: (
    revisionId: string,
    mode?: "read" | "edit" | "compare",
  ) => void;
  onOpenWork?: (work: RecentWork) => void;
  onOpenTarget?: (action: OverviewAction) => void;
  onImportPaper: (folder: boolean) => void;
  onAttachFolder: () => void;
  showProjectName?: boolean;
  error?: string | null;
  onDismissError?: () => void;
  busy?: boolean;
  initialPanel?: "brief" | "notes" | "draft";
  onPanelChange?: (panel: string | null) => void;
}

export function useOverviewData(props: OverviewProps) {
  const { recordVisit, embeddedDialogs } = useProjectEnvironment();
  const {
    data,
    workspace,
    workspaceId,
    sessions,
    active = true,
    transcript = null,
  } = props;
  const { folders } = useProjectFolders(workspace?.root ? workspaceId : null);
  const thin = isThinProject(data, workspace);
  const own = useMemo(
    () => projectSessions(sessions, workspaceId),
    [sessions, workspaceId],
  );
  const sessionIds = useMemo(() => own.map((session) => session.id), [own]);
  // Reload status sources only when the project data changed, not on every read.
  const mapStamp = useMemo(
    () => projectMapStamp(data, folders),
    [data, folders],
  );
  const stamp = useMemo(
    () => projectSignalsStamp(data, mapStamp),
    [data, mapStamp],
  );
  const { signals, loading, reload, checkRemote } = useProjectSignals({
    workspaceId,
    name: workspace?.name,
    root: workspace?.root ?? null,
    sessionIds,
    enabled: active && !thin,
    stamp,
  });
  // The paper, its exhibits and the code behind them, read from the folder.
  const reading = useProjectMap({
    workspaceId,
    root: workspace?.root ?? null,
    enabled: active && !thin,
    stamp: mapStamp,
    withChecks: true,
  });
  const map = reading.map;
  // Until the folder's first reading arrives the page cannot tell whether the
  // project has a paper, so it draws neither layout.
  const waiting = !thin && reading.pending && !map;

  const watching = useWatchedChecks(workspaceId, reading.checks);
  const files = data.inventory?.body.files;
  const [visit, setVisit] = useState<Visit>(() =>
    recordVisit(workspaceId, new Date(), files),
  );
  const [preferences, setPreferences] = useState<AttentionPreferences>(() =>
    embeddedDialogs ? {} : loadAttentionPreferences(workspaceId),
  );
  const [work, setWork] = useState<RecentWork[]>(() =>
    embeddedDialogs ? [] : recentWork(workspaceId),
  );
  useEffect(() => {
    if (!active) return;
    setVisit(recordVisit(workspaceId, new Date(), files));
    setWork(embeddedDialogs ? [] : recentWork(workspaceId));
  }, [active, workspaceId, files, embeddedDialogs]);
  const brief = useMemo(
    () =>
      briefNotes(data).find(
        (note) =>
          note.pinned || data.settings.body.briefNoteIds.includes(note.id),
      ),
    [data],
  );
  const nextStepNote = useMemo(() => savedNextStep(data), [data]);
  const conversation = useMemo(
    () => leftOff(data, sessions, workspaceId, transcript, payloadText),
    [data, sessions, workspaceId, transcript?.sessionId, transcript?.items],
  );
  const canContinue = Boolean(props.onOpenWork);
  const tiles = useMemo(() => {
    const picks = pickUpTiles(canContinue ? work : [], conversation);
    const latest = canContinue && work[0];
    if (!picks.length && latest)
      picks.push({
        id: "file",
        label: "Recent work",
        title: latest.title,
        where: "Continue",
        work: latest,
        at: latest.at,
      });
    return picks;
  }, [work, conversation, canContinue]);
  const documents = useMemo(() => workingDocuments(data), [data]);
  const sourceOf = useMemo(
    () => workingSourceResolver(data, workspace?.root),
    [data, workspace?.root],
  );
  // Keep an unrelated saved document separate from the folder's paper.
  const primary = useMemo(() => {
    const first = documents[0];
    if (!map?.paper || !first) return first;
    if (documentType(first.paper) !== "paper") return undefined;
    const path = sourceOf(first);
    return path && path !== map.paper.root ? undefined : first;
  }, [documents, map, sourceOf]);
  const recentIds = useMemo(
    () => tiles.flatMap((t) => (t.work?.revisionId ? [t.work.revisionId] : [])),
    [tiles],
  );
  const derived = useMemo(
    () =>
      thin
        ? []
        : [
            draftBlock(data, signals),
            syncBlock(data),
            roundBlock(signals),
            repositoryBlock(signals, new Date()),
          ].filter((block): block is OverviewBlock => Boolean(block)),
    [data, thin, signals],
  );
  const changed = useMemo(
    () =>
      (map?.exhibits ?? [])
        .filter(isBehind)
        .map((item): ReturnType<typeof attentionRows>[number] => ({
          id: "output:" + item.id,
          text: exhibitName(item) + " is out of date",
          category: "decision",
          detail:
            item.state.state === "behind_script"
              ? "Older than its script"
              : "Older than its data",
          version: JSON.stringify(item.state),
          action: {
            kind: "tab",
            tab: "exhibits",
            label: "Inspect",
            targetId: item.id,
          },
        })),
    [map],
  );
  const attention = useMemo(
    () =>
      orderAttention(
        [...changed, ...attentionRows(data, derived, folders)],
        preferences,
      ),
    [data, derived, folders, preferences, changed],
  );
  const due = attention.filter((row) => !deferred(row, preferences));
  const since = useMemo(
    () => (thin ? null : sinceBlock(data, signals, visit)),
    [data, signals, visit, thin],
  );
  // What changed since the last visit, in the paper's terms and by who did it.
  // A fetch or a commit changes the history and not the files.
  const repository = signals.repository;
  const sinceStamp = [
    mapStamp,
    repository?.head,
    repository?.upstream,
    repository?.ahead,
    repository?.behind,
    repository?.fetchedAt,
  ].join("\n");
  const history = useProjectSince({
    workspaceId,
    root: workspace?.root ?? null,
    since: visit.since,
    enabled: active && !thin,
    stamp: sinceStamp,
  });
  const caught = useMemo(() => {
    if (thin) return null;
    const input = catchUpInput({
      data,
      signals,
      visit,
      map,
      history,
      sessions: own,
      now: Date.now(),
    });
    return input ? catchUp(input) : null;
  }, [thin, data, signals, visit, map, history, own]);
  const showCatchUp = Boolean(caught?.groups.length);
  // Proofs to reread are those whose statements changed since the last visit.
  const theory = useMemo(
    () => (map?.statements?.length ? theoryRows(map, history) : []),
    [map, history],
  );
  const coverage = useMemo(
    () =>
      signals.responses?.length
        ? responseCoverage(signals.responses, data.applications, map)
        : null,
    [signals.responses, data.applications, map],
  );
  // Include automation results alongside the grouped changes.
  const automationRows = useMemo(
    () => since?.rows.filter((row) => row.id.startsWith("automation-")),
    [since],
  );
  const savePreferences = (next: AttentionPreferences) => {
    try {
      if (!embeddedDialogs) saveAttentionPreferences(workspaceId, next);
      setPreferences(next);
    } catch {
      props.reportError("Couldn't save the priority.");
    }
  };
  const acknowledge = () => {
    try {
      setVisit(
        embeddedDialogs
          ? { since: new Date().toISOString(), baseline: null }
          : markActivitySeen(workspaceId, new Date(), files),
      );
      return true;
    } catch {
      props.reportError("Couldn't mark these changes seen.");
      return false;
    }
  };

  const activity = useMemo(
    () =>
      showCatchUp && caught
        ? [
            ...caught.groups.map((group) => ({
              id: "group-" + group.id,
              text: group.name + " · " + group.text,
              detail: (group.waiting ? "Not merged · " : "") + group.meta,
              action: group.action,
            })),
            ...(automationRows ?? []),
          ]
        : (since?.rows ?? []),
    [caught, since, showCatchUp, automationRows],
  );

  return {
    reading,
    watching,
    waiting,
    thin,
    signals,
    loading,
    reload,
    checkRemote,
    brief,
    nextStepNote,
    tiles,
    work,
    own,
    primary,
    sourceOf,
    documents,
    recentIds,
    derived,
    theory,
    coverage,
    attention,
    due,
    preferences,
    savePreferences,
    since,
    caught,
    showCatchUp,
    automationRows,
    activity,
    acknowledge,
  };
}
export type OverviewData = ReturnType<typeof useOverviewData>;
/** The details Overview opens in a panel; everything else opens a view. */
export type OverviewPanel = "brief" | "notes" | "draft" | "theory";
export interface LayoutProps {
  model: OverviewData;
  project: OverviewProps;
  open: (panel: OverviewPanel) => void;
  act: (action: OverviewAction) => void;
  resume: (tile: PickUpTile) => void;
}
