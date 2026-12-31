/** Build configurations and receipts; preparation/saving stays in Manuscript. */
import { useEffect, useRef, useState } from "react";
import { studioClient } from "../../lib/studioClient";
import type { BuildRecord, BuildReceipt } from "../../lib/studioTypes";
import type { ProjectRecord } from "../../lib/projectTypes";
import { manuscriptDraftStorage } from "../../lib/manuscriptDraftStorage";
import { executionClient } from "../../lib/workbench/executionClient";
import type { ExecutionProfile } from "../../lib/workbench/executionTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { initialBuild } from "./ManuscriptBuildSheet";
import type { StudioProps } from "./shared";
import type { useStudioAction } from "./useStudioAction";
type Options = Pick<
  StudioProps,
  "workspaceId" | "documentId" | "data" | "onRefresh" | "active"
> &
  Pick<ReturnType<typeof useStudioAction>, "setError"> & { reopened: number };
export function useManuscriptBuilds({
  workspaceId,
  documentId,
  data,
  onRefresh,
  setError,
  reopened,
  active,
}: Options) {
  const draftStorage = manuscriptDraftStorage(workspaceId, documentId);
  const [builds, setBuilds] = useState<
    ProjectRecord<BuildRecord | BuildReceipt>[]
  >([]);
  const [buildsLoaded, setBuildsLoaded] = useState(false);
  const [config, setConfig] = useState(initialBuild);
  const [profiles, setProfiles] = useState<ExecutionProfile[]>([]);
  const [configId, selectConfigId] = useState("");
  /** Counts choices, so a load that began before one cannot undo it. */
  const choices = useRef(0);
  const setConfigId = (id: string) => {
    choices.current++;
    selectConfigId(id);
    try {
      draftStorage.saveBuild(id);
    } catch {
      /* Saved configurations remain in the project. */
    }
  };
  const [advanced, setAdvanced] = useState("");
  const [selectedBuild, setSelectedBuild] = useState("");
  const [compareBuild, setCompareBuild] = useState("");
  const belongsToDocument = (id?: string | null) =>
    documentId ? id === documentId : !id;
  /**
   * Shows loaded records. A chosen configuration that is no longer saved is
   * let go, so saving makes a new one instead of failing as a conflict.
   */
  const show = (
    records: ProjectRecord<BuildRecord | BuildReceipt>[],
    choice: number,
  ) => {
    setBuilds(records);
    if (choice !== choices.current) return;
    selectConfigId((id) =>
      id &&
      !records.some(
        (r) =>
          r.id === id &&
          r.body.recordType === "configuration" &&
          belongsToDocument(r.body.config.documentId),
      )
        ? ""
        : id,
    );
  };
  const refresh = async () => {
    const choice = choices.current;
    show(await studioClient.records(workspaceId, "build"), choice);
  };
  const shown = useRef(active);
  shown.current = active;
  // Only a LaTeX run can add a build record; other runs and refreshes of the
  // project do not read the records again.
  const latexRuns = data.executions
    .filter((e) => ["latex", "quarto", "typst"].includes(e.adapter))
    .map((e) => `${e.id}:${e.outcome}`)
    .join("|");
  useEffect(() => {
    // A hidden Write view reads again when it returns (`reopened`).
    if (shown.current === false) return;
    let stopped = false;
    const choice = choices.current;
    void Promise.all([
      studioClient.records(workspaceId, "build"),
      executionClient.listExecutionProfiles(workspaceId),
    ])
      .then(([v, p]) => {
        if (!stopped) {
          show(v, choice);
          setProfiles(p);
          setBuildsLoaded(true);
        }
      })
      .catch((e) => {
        if (!stopped) setError(workbenchErrorMessage(e));
      });
    return () => {
      stopped = true;
    };
  }, [workspaceId, latexRuns, setError, reopened]);
  const configs = builds.filter(
    (r): r is ProjectRecord<BuildRecord> =>
      r.body.recordType === "configuration" &&
      belongsToDocument(r.body.config.documentId),
  );
  const receipts = builds.filter(
    (r): r is ProjectRecord<BuildReceipt> =>
      r.body.recordType === "receipt" && belongsToDocument(r.body.documentId),
  );
  const chosen = configs.find((r) => r.id === configId);
  const finished = data.executions.filter(
    (e) =>
      !["queued", "running"].includes(e.outcome) &&
      ((!documentId &&
        e.adapter === "latex" &&
        !builds.some(
          (r) =>
            r.body.recordType === "configuration" &&
            r.body.config.documentId &&
            r.body.profile.id === e.profileId,
        )) ||
        configs.some((c) => c.body.profile.id === e.profileId)),
  );
  const latestBuild = receipts.some((r) => r.id === `build_${finished[0]?.id}`)
    ? `build_${finished[0].id}`
    : receipts[0]?.id;
  const shownBuild = selectedBuild || latestBuild || "";
  const receipt = receipts.find((r) => r.id === shownBuild)?.body;
  const comparison = receipts.find((r) => r.id === compareBuild)?.body;
  // A finished build's result opens by itself. inspectBuild returns the saved
  // record when one exists, so repeating it is harmless.
  const inspected = useRef(new Set<string>());
  useEffect(() => {
    const latest = finished[0];
    if (
      !buildsLoaded ||
      !latest ||
      inspected.current.has(latest.id) ||
      receipts.some((r) => r.id === `build_${latest.id}`)
    )
      return;
    inspected.current.add(latest.id);
    void studioClient
      .mutate(workspaceId, { action: "inspectBuild", executionId: latest.id })
      .then(async () => {
        await refresh();
        await onRefresh();
      })
      // The next load of the build records tries again.
      .catch(() => void inspected.current.delete(latest.id));
  }, [buildsLoaded, finished[0]?.id, builds]);
  return {
    buildsLoaded,
    config,
    setConfig,
    profiles,
    configId,
    setConfigId,
    advanced,
    setAdvanced,
    compareBuild,
    setCompareBuild,
    setSelectedBuild,
    configs,
    receipts,
    chosen,
    finished,
    latestBuild,
    shownBuild,
    receipt,
    comparison,
    refresh,
  };
}

export type ManuscriptBuildsState = ReturnType<typeof useManuscriptBuilds>;
