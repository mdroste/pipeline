import RunPreview from "./RunPreview";
import WorkflowPanel from "./WorkflowPanel";
import { prepareBatchDocuments, type BatchDocument } from "../lib/batchReview";
import PreparedModelTable from "./PreparedModelTable";
import { workflowProfileClient } from "../lib/workflowProfileClient";
import { configForRunPreview } from "../lib/appRunPreparation";
import { notify } from "./DialogService";
import { router } from "../lib/router";
import type { PipelineConfig } from "../lib/workflowTypes";
import "./BatchPanel.css";
import { Icon } from "../ui/icons";
import IconButton from "../ui/IconButton";
import "../ui/page.css";
import type { ExecutionPlanEnvelope } from "../lib/appRunPreparation";
import { useState, useEffect, useCallback, useRef } from "react";
import { appClient } from "../lib/appClient";
import { listen } from "@tauri-apps/api/event";
import { collectBatchListeners } from "../lib/batchListeners";
import { open } from "@tauri-apps/plugin-dialog";
import type { BatchJob } from "../lib/reviewTypes";
import type { InputSlot, VarSpec } from "../lib/workflowTypes";
import { inputSlotExtensions } from "../lib/pipelineHelpers";
import ReportIssueLink from "./ReportIssueLink";

interface Props {
  onClose: () => void;
  onOpenRun: (runId: string) => void;
  showClose?: boolean;
  /** Execution plan already loaded by the app shell for the active workflow. */
  preloadedSetup?: ExecutionPlanEnvelope | null;
}

function fmtDuration(secs: number): string {
  if (secs <= 0) return "";
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  return m > 0 ? `${m}m ${s}s` : `${s}s`;
}

function statusColor(status: string): string {
  switch (status) {
    case "done":
      return "text-success";
    case "failed":
      return "text-danger";
    case "running":
      return "text-running animate-pulse motion-reduce:animate-none";
    case "cancelled":
      return "text-ink-muted";
    default:
      return "text-ink-muted";
  }
}

// A choice list shows only its options, so a value outside them (including
// no default) starts unselected rather than silently showing the first one.
function initialVariableValue(spec: VarSpec): string {
  const value = spec.default ?? "";
  return spec.kind === "choice" &&
    spec.choices?.length &&
    !spec.choices.includes(value)
    ? ""
    : value;
}

/** Run one profile over many inputs, one at a time. Each input becomes a normal
 *  run in history; progress arrives via batch:progress events. */
export default function BatchPanel({
  onClose,
  onOpenRun,
  showClose = true,
  preloadedSetup = null,
}: Props) {
  const [preview, setPreview] = useState<{
    documents: BatchDocument[];
    config: PipelineConfig;
    variables: Record<string, string>;
    extraInputs: Record<string, string>;
  } | null>(null);
  const [designNames, setDesignNames] = useState<Record<string, string>>({});
  useEffect(() => {
    let live = true;
    void workflowProfileClient
      .profiles()
      .then((profiles) => {
        if (live)
          setDesignNames(
            Object.fromEntries(
              profiles.map((profile) => [profile.id, profile.name]),
            ),
          );
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, []);
  const queueActive = useRef(false);
  const [queuing, setQueuing] = useState(false);
  const [invalidSlot, setInvalidSlot] = useState<string | null>(null);
  const [designOpen, setDesignOpen] = useState(false);
  const [loadedSetup, setLoadedSetup] = useState(preloadedSetup);
  const initialSpecs = preloadedSetup?.variables ?? [];
  // Inputs staged before a batch starts.
  const [staged, setStaged] = useState<string[]>([]);
  // Live job list from the backend once a batch is running.
  const [jobs, setJobs] = useState<BatchJob[]>([]);
  const [inputMode, setInputMode] = useState(
    preloadedSetup?.configuredInputMode ||
      preloadedSetup?.inputMode ||
      "document",
  );
  const [variables, setVariables] = useState<VarSpec[]>(initialSpecs);
  const [variableValues, setVariableValues] = useState<Record<string, string>>(
    Object.fromEntries(
      initialSpecs.map((spec) => [spec.key, initialVariableValue(spec)]),
    ),
  );
  const [inputSlots, setInputSlots] = useState<InputSlot[]>(
    preloadedSetup?.inputSlots ?? [],
  );
  const [extraInputs, setExtraInputs] = useState<Record<string, string>>({});
  const [profileConfigSnapshotId, setProfileConfigSnapshotId] = useState<
    string | null
  >(preloadedSetup?.profileConfigSnapshotId ?? null);
  const [error, setError] = useState<string | null>(null);
  const [errorCanRetrySetup, setErrorCanRetrySetup] = useState(false);
  const [profileLoading, setProfileLoading] = useState(!preloadedSetup);
  const [listenersReady, setListenersReady] = useState(false);
  const [setupAttempt, setSetupAttempt] = useState(0);
  const [preparingStart, setPreparingStart] = useState(false);
  const profileRequest = useRef(0);

  const running = jobs.some(
    (j) => j.status === "running" || j.status === "pending",
  );
  const acceptsBatchInput = inputMode !== "none";

  const applySetup = useCallback((setup: ExecutionPlanEnvelope) => {
    setLoadedSetup(setup);
    const specs = setup.variables ?? [];
    setInputMode(setup.configuredInputMode || setup.inputMode || "document");
    setVariables(specs);
    setVariableValues(
      Object.fromEntries(
        specs.map((spec) => [spec.key, initialVariableValue(spec)]),
      ),
    );
    setInputSlots(setup.inputSlots ?? []);
    setExtraInputs({});
    setProfileConfigSnapshotId(setup.profileConfigSnapshotId);
  }, []);

  // The app shell may finish its startup plan while this lazy page is being
  // mounted. Apply that plan immediately; status/listener synchronization can
  // continue without holding the workflow options behind a loading message.
  useEffect(() => {
    if (!preloadedSetup || setupAttempt !== 0) return;
    applySetup(preloadedSetup);
    setProfileLoading(false);
  }, [applySetup, preloadedSetup, setupAttempt]);

  useEffect(() => {
    let live = true;
    let unlisteners: Array<() => void> = [];
    const request = ++profileRequest.current;
    const warmSetup = setupAttempt === 0 ? preloadedSetup : null;
    setProfileLoading(!warmSetup);
    setListenersReady(false);
    setError(null);
    setErrorCanRetrySetup(false);
    const listenerSetup = Promise.allSettled([
      listen<BatchJob[]>("batch:progress", (e) => setJobs(e.payload)),
      listen("batch:done", () =>
        appClient
          .batchStatus()
          .then(setJobs)
          .catch(() => {}),
      ),
    ]);
    listenerSetup
      .then((registrations) => {
        const registered = collectBatchListeners(registrations, live);
        if (!registered) return null;
        unlisteners = registered;
        setListenersReady(true);
        // Read status only after every event listener is active. Otherwise a
        // run can start between the initial status read and listener setup.
        return Promise.all([
          appClient.batchStatus(),
          warmSetup
            ? Promise.resolve(warmSetup)
            : appClient.executionPlan({
                variables: null,
                extraInputs: null,
                expectedProfileConfigSnapshotId: null,
                diff: false,
                paperPath: null,
              }),
        ]);
      })
      .then((result) => {
        if (!live || request !== profileRequest.current || !result) return;
        const [loadedJobs, setup] = result;
        setJobs(loadedJobs);
        // The warm setup is already editable. Do not reset a user's variable
        // or named-input choices when the slower status reads finish.
        if (!warmSetup) applySetup(setup);
        setError(null);
        setErrorCanRetrySetup(false);
        setProfileLoading(false);
      })
      .catch((caught) => {
        if (!live || request !== profileRequest.current) return;
        setError(
          `Batch setup could not be loaded: ${caught instanceof Error ? caught.message : String(caught)}`,
        );
        setErrorCanRetrySetup(true);
        setProfileLoading(false);
      });
    return () => {
      live = false;
      unlisteners.forEach((unlisten) => unlisten());
    };
  }, [applySetup, preloadedSetup, setupAttempt]);

  const prepareCurrentSetup = useCallback(
    async (paperPath?: string | null): Promise<ExecutionPlanEnvelope> => {
      if (!profileConfigSnapshotId) {
        throw new Error(
          "The active review design setup is not ready. Refresh it and review the options.",
        );
      }
      const setup = await appClient.executionPlan({
        variables: variableValues,
        extraInputs,
        expectedProfileConfigSnapshotId: profileConfigSnapshotId,
        diff: false,
        paperPath: paperPath ?? null,
        inputInterpretation: paperPath ? "document" : null,
      });
      if ((setup.configuredInputMode || setup.inputMode) === "none") {
        throw new Error(
          "This review design no longer accepts files or folders. Refresh the setup.",
        );
      }

      return setup;
    },
    [extraInputs, profileConfigSnapshotId, variableValues],
  );

  const pickExtraInput = useCallback(async (slot: InputSlot) => {
    setError(null);
    setErrorCanRetrySetup(false);
    try {
      const picked = await open({
        directory: slot.mode === "folder",
        multiple: false,
        ...(slot.mode === "folder"
          ? {}
          : {
              filters: [
                {
                  name: slot.label || "Input",
                  extensions: inputSlotExtensions(slot),
                },
              ],
            }),
      });
      if (typeof picked === "string") {
        setExtraInputs((current) => ({ ...current, [slot.key]: picked }));
      }
    } catch (caught) {
      const message = caught instanceof Error ? caught.message : String(caught);
      setError(
        `Could not open the ${slot.mode === "folder" ? "folder" : "file"} picker for “${
          slot.label || slot.key
        }”: ${message}`,
      );
    }
  }, []);

  const pickVariableFile = useCallback(async (spec: VarSpec) => {
    setError(null);
    setErrorCanRetrySetup(false);
    try {
      const picked = await open({
        directory: false,
        multiple: false,
        filters: [
          {
            name: spec.label || "Input",
            extensions: [
              "pdf",
              "tex",
              "txt",
              "md",
              "docx",
              "pptx",
              "json",
              "csv",
            ],
          },
        ],
      });
      if (typeof picked === "string") {
        setVariableValues((current) => ({ ...current, [spec.key]: picked }));
      }
    } catch (caught) {
      const message = caught instanceof Error ? caught.message : String(caught);
      setError(
        `Could not open the file picker for “${spec.label || spec.key}”: ${message}`,
      );
    }
  }, []);

  const addFiles = useCallback(async () => {
    setError(null);
    setErrorCanRetrySetup(false);
    try {
      const picked = await open({
        multiple: true,
        filters: [
          {
            name: "Documents and slides",
            extensions: ["pdf", "tex", "docx", "pptx"],
          },
        ],
      });
      if (Array.isArray(picked))
        setStaged((prev) => [...new Set([...prev, ...picked])]);
      else if (typeof picked === "string")
        setStaged((prev) => [...new Set([...prev, picked])]);
    } catch (caught) {
      const message = caught instanceof Error ? caught.message : String(caught);
      setError(`Could not open the file picker: ${message}`);
    }
  }, []);

  const addFolder = useCallback(async () => {
    setError(null);
    setErrorCanRetrySetup(false);
    let dir: string | string[] | null;
    try {
      dir = await open({ directory: true });
    } catch (caught) {
      const message = caught instanceof Error ? caught.message : String(caught);
      setError(`Could not open the folder picker: ${message}`);
      return;
    }
    if (typeof dir !== "string") return;
    try {
      const files = await appClient.inputFiles(dir);
      if (files.length === 0)
        setError(
          "No PDF, LaTeX, Word, or PowerPoint files found directly in that folder.",
        );
      setStaged((prev) => [...new Set([...prev, ...files])]);
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      setError(`Could not add files from the selected folder: ${message}`);
    }
  }, []);

  const removeStaged = (p: string) =>
    setStaged((prev) => prev.filter((x) => x !== p));

  const start = useCallback(async () => {
    setError(null);
    setErrorCanRetrySetup(false);
    setPreparingStart(true);
    try {
      const missing = inputSlots.find(
        (slot) => slot.required && !extraInputs[slot.key],
      );
      if (missing) {
        setInvalidSlot(missing.key);
        document.getElementById(`batch-input-${missing.key}`)?.focus();
        setError(
          `Select the required input “${missing.label || missing.key}” before starting.`,
        );
        return;
      }
      setInvalidSlot(null);
      const config = await workflowProfileClient.config();
      const documents = await prepareBatchDocuments(
        staged,
        prepareCurrentSetup,
      );
      setPreview({
        documents,
        config,
        variables: { ...variableValues },
        extraInputs: { ...extraInputs },
      });
    } catch (e) {
      setError(
        `${e instanceof Error ? e.message : String(e)} Refresh the workflow setup and review its options before retrying.`,
      );
      setErrorCanRetrySetup(true);
    } finally {
      setPreparingStart(false);
    }
  }, [extraInputs, inputSlots, prepareCurrentSetup, staged, variableValues]);

  const queue = async () => {
    if (!preview || queueActive.current) return;
    queueActive.current = true;
    setQueuing(true);
    setError(null);
    try {
      await appClient.startBatch({
        paths: preview.documents.map((doc) => doc.path),
        variables: preview.variables,
        extraInputs: preview.extraInputs,
        expectedProfileConfigSnapshotId:
          preview.documents[0].plan.profileConfigSnapshotId,
        expectedProfileSnapshotId: preview.documents[0].plan.profileSnapshotId,
      });
      setPreview(null);
      setStaged([]);
    } catch (cause) {
      setPreview(null);
      setError(String(cause));
    } finally {
      queueActive.current = false;
      setQueuing(false);
    }
  };
  const cancel = useCallback(async () => {
    setError(null);
    setErrorCanRetrySetup(false);
    try {
      await appClient.cancelBatch();
    } catch (caught) {
      const message = caught instanceof Error ? caught.message : String(caught);
      setError(`Batch cancellation failed: ${message}`);
    }
  }, []);

  const done = jobs.filter((j) => j.status === "done").length;
  const cancelled = jobs.filter((j) => j.status === "cancelled").length;
  const failed = jobs.filter((j) => j.status === "failed").length;
  const batchSnapshot = jobs.find(
    (job) => job.profile_id || job.profile_snapshot_id,
  );
  const optionSummary = [
    variables.length > 0
      ? `variables: ${variables.map((spec) => spec.label || spec.key).join(", ")}`
      : "",
    inputSlots.length > 0
      ? `named inputs: ${inputSlots.map((slot) => slot.label || slot.key).join(", ")}`
      : "",
  ]
    .filter(Boolean)
    .join(" · ");

  return (
    <div className="ui-layout-workspace flex flex-col h-full">
      <div className="ui-workspace-header flex flex-wrap items-center gap-3">
        <h1 className="ui-workspace-title">Batch reviews</h1>
        <span className="text-xs text-ink-muted">
          Review each document in turn using the selected review design.
        </span>
        {showClose && (
          <IconButton
            type="button"
            onClick={onClose}
            className="ml-auto"
            label="Close batch"
          >
            <Icon name="close" className="h-4 w-4" />
          </IconButton>
        )}
      </div>

      <div className="batch-setup flex-1 overflow-auto p-4 space-y-4">
        {!running && (
          <section
            className="border-b border-line pb-4"
            aria-label="Batch review design"
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="text-ui-label">
                Review design ·{" "}
                {loadedSetup
                  ? designNames[loadedSetup.profileId] || loadedSetup.profileId
                  : "Loading…"}
              </span>
              <button
                className="ui-button ui-button--sm"
                aria-expanded={designOpen}
                disabled={preparingStart}
                onClick={() => setDesignOpen(!designOpen)}
              >
                Change design
              </button>
            </div>
            {designOpen && (
              <WorkflowPanel
                disabled={preparingStart}
                refreshKey={setupAttempt}
                onConfigure={() => void router.navigate({ page: "pipeline" })}
                onProfileChange={() => {
                  setDesignOpen(false);
                  setSetupAttempt((v) => v + 1);
                }}
              />
            )}
            <PreparedModelTable entries={loadedSetup?.modelRoster} />
          </section>
        )}
        {error && (
          <div
            role="alert"
            className="flex items-start gap-3 p-3 bg-danger-soft border border-danger rounded text-sm text-danger"
          >
            <span className="flex-1">
              {error}
              <ReportIssueLink />
            </span>
            {errorCanRetrySetup && (
              <button
                type="button"
                onClick={() => setSetupAttempt((attempt) => attempt + 1)}
                className="shrink-0 rounded border border-danger px-2 py-1 text-ui-label font-medium"
              >
                Retry setup
              </button>
            )}
          </div>
        )}

        {profileLoading && (
          <p role="status" className="text-sm text-ink-muted">
            Loading active workflow…
          </p>
        )}

        {!profileLoading && !acceptsBatchInput && (
          <div role="note" className="ui-notice ui-notice--warning">
            <p className="font-medium">
              This workflow does not accept batch inputs.
            </p>
            <p className="mt-1 text-xs leading-5">
              Choose a review design that accepts documents or folders, then add
              files.
            </p>
          </div>
        )}

        {acceptsBatchInput &&
          (variables.length > 0 || inputSlots.length > 0) &&
          !running && (
            <fieldset
              disabled={preparingStart}
              className="min-w-0 border-b border-line pb-4 space-y-3"
            >
              <h3 className="text-sm font-medium text-gray-700 dark:text-gray-300">
                Shared report options
              </h3>
              <p className="text-xs text-ink-muted">
                Use these options for every review in the batch.
              </p>
              {variables.map((spec) => {
                const id = `batch-variable-${spec.key}`;
                return (
                  <div key={spec.key} className="batch-field">
                    <label htmlFor={id} className="text-ink">
                      {spec.label || spec.key}
                    </label>
                    {spec.kind === "choice" && spec.choices?.length ? (
                      <select
                        id={id}
                        value={variableValues[spec.key] ?? ""}
                        onChange={(event) =>
                          setVariableValues((current) => ({
                            ...current,
                            [spec.key]: event.target.value,
                          }))
                        }
                        className="min-w-0 rounded border border-gray-300 bg-white px-2 py-1 text-sm text-gray-900 dark:border-gray-600 dark:bg-gray-800 dark:text-gray-200"
                      >
                        {!spec.choices.includes(
                          variableValues[spec.key] ?? "",
                        ) && (
                          <option value="" disabled>
                            Choose…
                          </option>
                        )}
                        {spec.choices.map((choice) => (
                          <option key={choice} value={choice}>
                            {choice}
                          </option>
                        ))}
                      </select>
                    ) : (
                      <input
                        id={id}
                        value={variableValues[spec.key] ?? ""}
                        onChange={(event) =>
                          setVariableValues((current) => ({
                            ...current,
                            [spec.key]: event.target.value,
                          }))
                        }
                        className="min-w-0 rounded border border-gray-300 bg-white px-2 py-1 text-sm text-gray-900 dark:border-gray-600 dark:bg-gray-800 dark:text-gray-200"
                      />
                    )}
                    {spec.kind === "file" ? (
                      <button
                        type="button"
                        onClick={() => pickVariableFile(spec)}
                        aria-label={`Choose ${spec.label || spec.key}`}
                        className="rounded border border-gray-300 px-2.5 py-1 text-gray-700 dark:border-gray-600 dark:text-gray-300"
                      >
                        Choose…
                      </button>
                    ) : (
                      <span />
                    )}
                  </div>
                );
              })}
              {inputSlots.map((slot) => (
                <div key={slot.key} className="batch-field">
                  <label
                    htmlFor={`batch-input-${slot.key}`}
                    className="text-ink"
                  >
                    {slot.label || slot.key}
                    {slot.required ? " (required)" : ""}
                  </label>
                  <button
                    type="button"
                    onClick={() => pickExtraInput(slot)}
                    id={`batch-input-${slot.key}`}
                    aria-label={`Choose ${slot.label || slot.key}`}
                    aria-invalid={
                      invalidSlot === slot.key && !extraInputs[slot.key]
                    }
                    aria-describedby={
                      invalidSlot === slot.key && !extraInputs[slot.key]
                        ? `batch-input-error-${slot.key}`
                        : undefined
                    }
                    className="ui-button ui-button--sm"
                  >
                    Choose…
                  </button>
                  <div className="min-w-0 text-ui-meta text-ink-muted">
                    {extraInputs[slot.key] ? (
                      <details>
                        <summary className="cursor-pointer break-words">
                          {extraInputs[slot.key].split(/[\\/]/).pop()}
                        </summary>
                        <p className="break-all select-text">
                          {extraInputs[slot.key]}
                        </p>
                      </details>
                    ) : (
                      "Not selected"
                    )}
                    {invalidSlot === slot.key && !extraInputs[slot.key] && (
                      <p
                        id={`batch-input-error-${slot.key}`}
                        role="alert"
                        className="text-danger"
                      >
                        Choose this input to continue.
                      </p>
                    )}
                  </div>
                </div>
              ))}
            </fieldset>
          )}
        {/* Staging area (before start) */}
        {acceptsBatchInput && !profileLoading && !running && (
          <fieldset disabled={preparingStart} className="min-w-0">
            <div className="flex items-center gap-2 mb-2">
              <button type="button" onClick={addFiles} className="ui-button">
                Add files…
              </button>
              <button type="button" onClick={addFolder} className="ui-button">
                Add folder…
              </button>
            </div>
            {staged.length > 0 ? (
              <div className="space-y-1">
                {staged.map((p) => (
                  <div
                    key={p}
                    className="flex items-center gap-2 text-ui-label text-ink py-2 border-b border-line hover:bg-sunken"
                  >
                    <span className="flex-1 truncate" title={p}>
                      {p.split(/[\\/]/).pop()}
                    </span>
                    {invalidSlot && !extraInputs[invalidSlot] && (
                      <button
                        type="button"
                        className="text-danger underline"
                        onClick={() =>
                          document
                            .getElementById("batch-input-" + invalidSlot)
                            ?.focus()
                        }
                      >
                        Choose{" "}
                        {inputSlots.find((slot) => slot.key === invalidSlot)
                          ?.label || invalidSlot}
                      </button>
                    )}
                    <IconButton
                      type="button"
                      onClick={() => removeStaged(p)}
                      label={`Remove ${p.split(/[\\/]/).pop()}`}
                    >
                      <Icon name="close" className="h-4 w-4" />
                    </IconButton>
                  </div>
                ))}
              </div>
            ) : (
              <p className="text-sm text-ink-muted px-2">
                Add files or a folder of PDF, LaTeX, Word, or PowerPoint
                documents to queue.
              </p>
            )}
          </fieldset>
        )}
        {/* Running / finished job list */}
        {jobs.length > 0 && (
          <div>
            {batchSnapshot && (
              <p className="mb-2 break-all rounded bg-gray-50 px-3 py-2 text-ui-meta text-gray-500 dark:bg-gray-800/50 dark:text-gray-400">
                Saved review design{" "}
                <span className="font-mono">
                  {batchSnapshot.profile_id || "unknown"}
                </span>
                {batchSnapshot.profile_snapshot_id && (
                  <>
                    {" "}
                    · snapshot{" "}
                    <span className="font-mono">
                      {batchSnapshot.profile_snapshot_id}
                    </span>
                  </>
                )}
                {optionSummary && <> · {optionSummary}</>}
              </p>
            )}
            <div className="flex items-center justify-between mb-2">
              <h3 className="text-sm font-medium text-gray-700 dark:text-gray-300">
                Jobs {done + failed + cancelled}/{jobs.length} finished · {done}{" "}
                completed
                {cancelled > 0 && ` · ${cancelled} cancelled`}
                {failed > 0 && (
                  <span className="text-danger"> · {failed} failed</span>
                )}
              </h3>
              {running && (
                <button
                  onClick={cancel}
                  className="px-3 py-1 text-ui-label rounded-lg border border-danger text-danger hover:bg-danger-soft"
                >
                  Cancel batch
                </button>
              )}
            </div>
            <div className="space-y-1">
              {jobs.map((j, i) => (
                <div
                  key={i}
                  className="flex flex-wrap items-center gap-3 text-ui-label py-3 border-b border-line"
                >
                  <span
                    className="flex-1 truncate text-gray-800 dark:text-gray-200"
                    title={j.path}
                  >
                    {j.name}
                  </span>
                  {j.duration_secs > 0 && (
                    <span className="text-xs text-ink-muted tabular-nums">
                      {fmtDuration(j.duration_secs)}
                    </span>
                  )}
                  <span
                    className={`text-xs font-medium ${statusColor(j.status)}`}
                  >
                    {j.status}
                  </span>
                  {j.run_id && (
                    <button
                      onClick={() => onOpenRun(j.run_id!)}
                      className="text-ui-label text-blue-600 dark:text-blue-400 hover:underline"
                    >
                      Open
                    </button>
                  )}
                  {j.error && (
                    <details className="basis-full text-ui-label text-danger">
                      <summary className="cursor-pointer">
                        Failure details for {j.name}
                      </summary>
                      <p className="mt-2 whitespace-pre-wrap break-words select-text">
                        {j.error}
                      </p>
                      <button
                        className="ui-button ui-button--sm mt-2"
                        onClick={() =>
                          void navigator.clipboard.writeText(j.error!).then(
                            () => notify("Details copied.", "success"),
                            () =>
                              setError(
                                "Could not copy details. Select the message to copy it.",
                              ),
                          )
                        }
                      >
                        Copy details
                      </button>
                    </details>
                  )}
                </div>
              ))}
            </div>
          </div>
        )}
      </div>
      {!running && (
        <footer className="flex shrink-0 items-center justify-between gap-3 border-t border-line bg-surface px-4 py-3">
          <span className="text-ui-meta text-ink-muted">
            {staged.length} document{staged.length === 1 ? "" : "s"}
          </span>
          <button
            type="button"
            onClick={() => void start()}
            disabled={
              !acceptsBatchInput ||
              !staged.length ||
              !listenersReady ||
              !profileConfigSnapshotId ||
              preparingStart ||
              profileLoading
            }
            className="ui-button ui-button--primary"
          >
            {preparingStart ? "Preparing preview…" : "Preview batch"}
          </button>
        </footer>
      )}
      {preview && (
        <RunPreview
          batch
          designName={designNames[preview.documents[0].plan.profileId]}
          batchCount={preview.documents.length}
          busy={queuing}
          error={error}
          plan={preview.documents[0].plan}
          batchDocuments={preview.documents}
          extraInputs={preview.extraInputs}
          config={configForRunPreview(
            preview.config,
            preview.documents[0].plan.parallelAgents ?? [],
            null,
            preview.documents[0].plan.mergeAgent,
            preview.documents[0].plan.sequentialAgent,
          )}
          inputPath={preview.documents[0].path}
          onCancel={() => {
            setPreview(null);
            setError(null);
          }}
          onRun={() => void queue()}
          details={
            Object.keys(preview.variables).length > 0 && (
              <details className="mt-4">
                <summary className="cursor-pointer text-ui-label">
                  Shared review options
                </summary>
                <dl className="text-ui-label">
                  {Object.entries(preview.variables).map(([key, value]) => (
                    <div key={key}>
                      <dt>
                        {variables.find((v) => v.key === key)?.label ||
                          inputSlots.find((v) => v.key === key)?.label ||
                          key}
                      </dt>
                      <dd className="break-all">{value || "Not set"}</dd>
                    </div>
                  ))}
                </dl>
              </details>
            )
          }
        />
      )}
    </div>
  );
}
