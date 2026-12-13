import { useCallback, useEffect, useRef, useState } from "react";
import { engineClient } from "../lib/engineClient";
import { storageClient } from "../lib/storageClient";
import { confirmDialog } from "./DialogService";
import { listen, UnlistenFn } from "@tauri-apps/api/event";
import type { EngineDownloadProgress, EngineStatus } from "../lib/engineTypes";
import EngineInstallStatus, { type PhaseStatus } from "./EngineInstallStatus";
import InfoButton from "./InfoButton";
import ReportIssueLink from "./ReportIssueLink";

/** Cap the streamed install log kept in memory. */
const MAX_LOG_LINES = 200;

/** Status poll while an install started before this panel mounted runs. */
const BACKGROUND_POLL_MS = 2500;

/**
 * Installable native extraction engines. Everything lands under
 * ~/.pipeline/native/ and is removed by Uninstall.
 */
export default function EnginesPanel({
  onSystemChange,
  onEngineStatusChange,
  allowUninstall = true,
}: {
  onSystemChange?: () => void;
  onEngineStatusChange?: (engines: EngineStatus[]) => void;
  /** The setup guide installs and repairs only; Settings also removes. */
  allowUninstall?: boolean;
}) {
  const [engines, setEngines] = useState<EngineStatus[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const [phases, setPhases] = useState<Record<string, PhaseStatus>>({});
  const [download, setDownload] = useState<EngineDownloadProgress | null>(null);
  const [logLines, setLogLines] = useState<string[]>([]);
  const [uninstalling, setUninstalling] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [repaired, setRepaired] = useState<string | null>(null);
  const [listenersReady, setListenersReady] = useState(false);
  const [listenerError, setListenerError] = useState<string | null>(null);
  const [listenerAttempt, setListenerAttempt] = useState(0);
  const [engineStatusError, setEngineStatusError] = useState<string | null>(
    null,
  );
  const [refreshingStatus, setRefreshingStatus] = useState(true);
  const [openDirError, setOpenDirError] = useState<string | null>(null);
  const [openingPipelineDir, setOpeningPipelineDir] = useState(false);
  const refreshGeneration = useRef(0);
  const backgroundInstalls = useRef(new Set<string>());
  const cancelRequested = useRef(false);

  const refresh = useCallback(() => {
    const generation = ++refreshGeneration.current;
    setRefreshingStatus(true);
    setEngineStatusError(null);

    const engineRequest = engineClient.list();

    void engineRequest.then(
      (next) => {
        if (refreshGeneration.current !== generation) return;
        setEngines(next);
        onEngineStatusChange?.(next);
        const activeProgress = next.find(
          (engine) => engine.installing && engine.install_progress,
        )?.install_progress;
        if (activeProgress) {
          setPhases(activeProgress.phases as Record<string, PhaseStatus>);
          setDownload(activeProgress.download ?? null);
          setLogLines(activeProgress.log_lines.slice(-MAX_LOG_LINES));
        }
        setEngineStatusError(null);
      },
      (reason) => {
        if (refreshGeneration.current !== generation) return;
        setEngines([]);
        onEngineStatusChange?.([]);
        const detail =
          reason instanceof Error ? reason.message : String(reason);
        setEngineStatusError(`Could not check the local parser: ${detail}`);
      },
    );
    void Promise.allSettled([engineRequest]).then(() => {
      if (refreshGeneration.current === generation) setRefreshingStatus(false);
    });
  }, [onEngineStatusChange]);

  const openPipelineDir = useCallback(async () => {
    setOpenDirError(null);
    setOpeningPipelineDir(true);
    try {
      await storageClient.openDirectory();
    } catch (e) {
      const detail = e instanceof Error ? e.message : String(e);
      setOpenDirError(`Could not open ~/.pipeline/: ${detail}`);
    } finally {
      setOpeningPipelineDir(false);
    }
  }, []);

  useEffect(() => {
    refresh();
    return () => {
      refreshGeneration.current += 1;
    };
  }, [refresh]);

  useEffect(() => {
    let live = true;
    let unlistens: UnlistenFn[] = [];
    setListenersReady(false);
    setListenerError(null);
    void Promise.allSettled([
      listen<{ engine: string; phase: string; status: string }>(
        "engines:phase",
        (e) => {
          setPhases((p) => ({
            ...p,
            [e.payload.phase]: e.payload.status as PhaseStatus,
          }));
        },
      ),
      listen<{ download: EngineDownloadProgress | null }>(
        "engines:download",
        (e) => setDownload(e.payload.download),
      ),
      listen<{ line: string }>("engines:log", (e) => {
        setLogLines((l) => [...l.slice(-(MAX_LOG_LINES - 1)), e.payload.line]);
      }),
      listen("engines:changed", () => refresh()),
    ]).then((registrations) => {
      const registered = registrations.flatMap((registration) =>
        registration.status === "fulfilled" ? [registration.value] : [],
      );
      const failed = registrations.find(
        (registration): registration is PromiseRejectedResult =>
          registration.status === "rejected",
      );
      if (!live || failed) {
        registered.forEach((unlisten) => unlisten());
        if (live && failed) {
          setListenerError(
            `Could not track install progress: ${
              failed.reason instanceof Error
                ? failed.reason.message
                : String(failed.reason)
            }. Retry before you install or uninstall the parser.`,
          );
        }
        return;
      }
      unlistens = registered;
      setListenersReady(true);
    });
    return () => {
      live = false;
      unlistens.forEach((unlisten) => unlisten());
    };
  }, [listenerAttempt, refresh]);

  // The installer leaves sound files alone and rebuilds what fails its check,
  // so repairing is the same call as installing.
  const install = async (id: string, repairLabel?: string) => {
    cancelRequested.current = false;
    setBusy(id);
    setError(null);
    setRepaired(null);
    setPhases({});
    setDownload(null);
    setLogLines([]);
    try {
      await engineClient.install({ engineId: id });
      onSystemChange?.();
      if (repairLabel) setRepaired(repairLabel);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(null);
      setDownload(null);
      refresh();
    }
  };

  const uninstall = async (id: string) => {
    if (
      !(await confirmDialog(
        "Uninstall this parser and remove its installed software and model files?",
        {
          title: "Uninstall parser",
          confirmLabel: "Uninstall",
          destructive: true,
        },
      ))
    ) {
      return;
    }
    setBusy(id);
    setUninstalling(true);
    setError(null);
    setRepaired(null);
    setPhases({});
    setDownload(null);
    setLogLines([]);
    try {
      await engineClient.uninstall({ engineId: id });
      onSystemChange?.();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(null);
      setUninstalling(false);
      refresh();
    }
  };

  const cancel = async () => {
    setError(null);
    cancelRequested.current = true;
    try {
      await engineClient.cancelInstall();
    } catch (caught) {
      const detail = caught instanceof Error ? caught.message : String(caught);
      setError(`Could not cancel the install: ${detail}`);
    }
  };

  // An install started elsewhere (e.g. before this panel mounted).
  const backendBusy = engines.some((e) => e.installing);
  const watchingBackground = backendBusy && busy === null;

  // Poll as well as listening for changes, so a remounted panel also follows
  // manual installs that started before it subscribed.
  useEffect(() => {
    if (!watchingBackground) return;
    const timer = window.setInterval(refresh, BACKGROUND_POLL_MS);
    return () => window.clearInterval(timer);
  }, [refresh, watchingBackground]);

  useEffect(() => {
    if (busy !== null) return;
    const finished: EngineStatus[] = [];
    for (const engine of engines) {
      if (engine.installing) backgroundInstalls.current.add(engine.id);
      else if (backgroundInstalls.current.delete(engine.id))
        finished.push(engine);
    }
    if (!finished.length) return;
    onSystemChange?.();
    const failed = finished.find(
      (engine) => !engine.installed && !engine.setup_message,
    );
    if (failed && !cancelRequested.current)
      setError(
        `${failed.label} didn’t finish installing. Choose Install to try again.`,
      );
    cancelRequested.current = false;
  }, [busy, engines, onSystemChange]);

  return (
    <div>
      <div className="mb-3 flex items-center gap-1.5">
        <h4 className="text-sm font-semibold text-gray-900 dark:text-gray-100">
          Local parser
        </h4>
        <InfoButton label="Local parser">
          The parser is installed in{" "}
          <button
            type="button"
            onClick={openPipelineDir}
            disabled={openingPipelineDir}
            aria-busy={openingPipelineDir || undefined}
            className="font-mono text-blue-600 hover:underline dark:text-blue-400"
          >
            ~/.pipeline/
          </button>
          .
        </InfoButton>
      </div>

      {openDirError && (
        <p role="alert" className="mb-3 text-xs text-danger">
          {openDirError}
          <ReportIssueLink />
        </p>
      )}

      {engineStatusError && (
        <div
          role="alert"
          className="mb-3 flex items-start gap-3 rounded-lg border border-danger bg-danger-soft p-3 text-xs text-danger"
        >
          <span className="flex-1">
            {engineStatusError}
            <ReportIssueLink />
          </span>
          <button
            type="button"
            onClick={refresh}
            className="shrink-0 rounded border border-danger px-2 py-1 font-medium"
          >
            Retry status
          </button>
        </div>
      )}

      {listenerError && (
        <div
          role="alert"
          className="mb-3 flex items-start gap-3 rounded-lg border border-danger bg-danger-soft p-3 text-xs text-danger"
        >
          <span className="flex-1">
            {listenerError}
            <ReportIssueLink />
          </span>
          <button
            type="button"
            onClick={() => setListenerAttempt((attempt) => attempt + 1)}
            className="shrink-0 rounded border border-danger px-2 py-1 font-medium"
          >
            Retry connection
          </button>
        </div>
      )}

      <div className="space-y-3">
        {engines.map((engine) => {
          const isBusy =
            busy === engine.id || (engine.installing && busy === null);
          const actionBlocked = !listenersReady || backendBusy || busy !== null;
          const available = engine.available !== false;
          return (
            <div
              key={engine.id}
              className="rounded-lg border border-gray-200 dark:border-gray-700 p-4 space-y-3"
            >
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="flex items-center gap-2">
                  <span className="text-sm font-semibold text-gray-900 dark:text-gray-100">
                    {engine.label}
                  </span>
                  {!available ? (
                    <span className="text-ui-meta uppercase tracking-wider font-medium px-1.5 py-0.5 rounded bg-warning-soft text-warning">
                      unavailable
                    </span>
                  ) : engine.installed ? (
                    <span className="text-ui-meta uppercase tracking-wider font-medium px-1.5 py-0.5 rounded bg-success-soft text-success">
                      installed
                      {engine.version &&
                      !engine.version.startsWith("paddleocr-")
                        ? ` v${engine.version}`
                        : ""}
                    </span>
                  ) : (
                    <span className="text-ui-meta uppercase tracking-wider font-medium px-1.5 py-0.5 rounded bg-gray-200 text-gray-600 dark:bg-gray-700 dark:text-gray-300">
                      not installed
                    </span>
                  )}
                </div>
                <div className="flex items-center gap-2 shrink-0">
                  {isBusy ? (
                    <button
                      type="button"
                      onClick={cancel}
                      className="text-ui-label py-1.5 px-3 rounded-lg border border-gray-300 dark:border-gray-600 text-gray-600 dark:text-gray-300 hover:bg-gray-100 dark:hover:bg-gray-800 transition-colors"
                    >
                      Cancel
                    </button>
                  ) : engine.installed || engine.update_version ? (
                    <>
                      <button
                        type="button"
                        onClick={() =>
                          install(
                            engine.id,
                            engine.update_version ? undefined : engine.label,
                          )
                        }
                        disabled={actionBlocked || !available}
                        className="text-ui-label py-1.5 px-3 rounded-lg border border-gray-300 dark:border-gray-600 text-gray-600 dark:text-gray-300 hover:bg-gray-100 dark:hover:bg-gray-800 transition-colors"
                      >
                        {engine.update_version
                          ? `Update to ${engine.update_version}`
                          : "Repair"}
                      </button>
                      {allowUninstall && (
                        <button
                          type="button"
                          onClick={() => uninstall(engine.id)}
                          disabled={actionBlocked}
                          className="text-ui-label py-1.5 px-3 rounded-lg border border-gray-300 dark:border-gray-600 text-gray-600 dark:text-gray-300 hover:bg-gray-100 dark:hover:bg-gray-800 transition-colors"
                        >
                          {engine.update_version ? "Remove" : "Uninstall"}
                        </button>
                      )}
                    </>
                  ) : (
                    <button
                      type="button"
                      onClick={() => install(engine.id)}
                      disabled={actionBlocked || !available}
                      className="ui-button ui-button--primary ui-button--sm"
                    >
                      Install (~{(engine.est_download_mb / 1000).toFixed(1)} GB)
                    </button>
                  )}
                </div>
              </div>

              <p className="text-xs text-gray-500 dark:text-gray-400 leading-relaxed">
                {engine.description}
              </p>

              {!available && engine.unavailable_reason && (
                <p className="text-xs text-warning leading-relaxed">
                  {engine.unavailable_reason}
                </p>
              )}

              {engine.setup_message && !isBusy && (
                <p
                  role="status"
                  className="text-xs text-warning leading-relaxed"
                >
                  {engine.setup_message}
                </p>
              )}

              {engine.installed && engine.managed_stack_mb > 0 && (
                <p className="text-xs text-gray-500 dark:text-gray-400">
                  Disk usage: {(engine.managed_stack_mb / 1000).toFixed(1)} GB
                </p>
              )}

              {uninstalling && isBusy ? (
                <p
                  className="text-xs text-gray-500 dark:text-gray-400"
                  role="status"
                >
                  Removing {engine.label}…
                </p>
              ) : (
                <>
                  {isBusy && (
                    <p
                      className="text-xs text-blue-700 dark:text-blue-300"
                      role="status"
                    >
                      Installation continues in the background if you leave this
                      page.
                    </p>
                  )}
                  {(isBusy || (error && logLines.length > 0)) && (
                    <EngineInstallStatus
                      active={isBusy}
                      phases={phases}
                      download={download}
                      logLines={logLines}
                    />
                  )}
                </>
              )}
            </div>
          );
        })}
      </div>

      {refreshingStatus && engines.length === 0 && !engineStatusError && (
        <p role="status" className="text-xs text-gray-500 dark:text-gray-400">
          Loading local parser status…
        </p>
      )}
      {!refreshingStatus && !engineStatusError && engines.length === 0 && (
        <p className="text-xs text-gray-500 dark:text-gray-400">
          No local parsers are available to install.
        </p>
      )}

      {repaired && (
        <p
          className="mt-3 text-xs text-gray-500 dark:text-gray-400"
          role="status"
        >
          {repaired} is checked and ready.
        </p>
      )}

      {error && (
        <p className="mt-3 text-xs text-danger" role="alert">
          {error}
          <ReportIssueLink />
        </p>
      )}
    </div>
  );
}
