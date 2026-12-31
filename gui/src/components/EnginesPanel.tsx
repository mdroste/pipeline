import { useCallback, useEffect, useRef, useState } from "react";
import { engineClient } from "../lib/engineClient";
import { storageClient } from "../lib/storageClient";
import { confirmDialog } from "./DialogService";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { listenNative } from "../lib/nativeEvents";
import type { EngineDownloadProgress, EngineStatus } from "../lib/engineTypes";
import EngineInstallStatus, { type PhaseStatus } from "./EngineInstallStatus";
import { isWindows } from "../lib/platform";
import { couldnt, workbenchErrorMessage } from "../lib/workbenchError";
import { Badge, Button, Notice, Skeleton } from "../ui";

/** Cap the streamed install log kept in memory. */
const MAX_LOG_LINES = 200;

/** Status poll while an install started before this panel mounted runs. */
const BACKGROUND_POLL_MS = 2500;

/**
 * Installable native extraction engines: the Full Parser and, on Windows, its
 * graphics card recognition. Everything lands under ~/.pipeline/native/ and
 * is removed by Uninstall. Researchers know the parser only as the Full
 * Parser, so its description in engines.rs, which names its model, isn't shown.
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
        setEngineStatusError(couldnt("check the Full Parser", reason));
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
      setOpenDirError(couldnt("open ~/.pipeline/", e));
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
      listenNative("engines:phase", (e) => {
        setPhases((p) => ({
          ...p,
          [e.payload.phase]: e.payload.status as PhaseStatus,
        }));
      }),
      listenNative("engines:download", (e) => setDownload(e.payload.download)),
      listenNative("engines:log", (e) => {
        setLogLines((l) => [...l.slice(-(MAX_LOG_LINES - 1)), e.payload.line]);
      }),
      listenNative("engines:changed", () => refresh()),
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
            `${couldnt("follow install progress", failed.reason)} Retry before you install or uninstall the parser.`,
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
      setError(workbenchErrorMessage(e));
    } finally {
      setBusy(null);
      setDownload(null);
      refresh();
    }
  };

  const uninstall = async (id: string) => {
    if (
      !(await confirmDialog(
        "This removes its installed software and model files. You can install it again later.",
        {
          title: "Uninstall the Full Parser?",
          confirmLabel: "Uninstall Full Parser",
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
      setError(workbenchErrorMessage(e));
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
      setError(couldnt("stop the install", caught));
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
        `Couldn’t finish installing ${failed.label}. Choose ${
          failed.damaged ? "Repair" : "Install"
        } to retry.`,
      );
    cancelRequested.current = false;
  }, [busy, engines, onSystemChange]);

  return (
    <div className="space-y-3">
      {openDirError && (
        <Notice tone="error" role="alert">
          {openDirError}
        </Notice>
      )}

      {engineStatusError && (
        <Notice
          tone="error"
          role="alert"
          action={
            <Button size="sm" onClick={refresh}>
              Retry
            </Button>
          }
        >
          {engineStatusError}
        </Notice>
      )}

      {listenerError && (
        <Notice
          tone="error"
          role="alert"
          action={
            <Button
              size="sm"
              onClick={() => setListenerAttempt((attempt) => attempt + 1)}
            >
              Retry
            </Button>
          }
        >
          {listenerError}
        </Notice>
      )}

      {engines.map((engine) => {
        const isBusy =
          busy === engine.id || (engine.installing && busy === null);
        const actionBlocked = !listenersReady || backendBusy || busy !== null;
        const available = engine.available !== false;
        // Managed releases have long internal names; only a short version
        // number is worth showing.
        const version =
          engine.version && !engine.version.startsWith("paddleocr-")
            ? engine.version
            : null;
        return (
          <section
            key={engine.id}
            aria-label={engine.label}
            className="space-y-3 border-t border-line pt-4"
          >
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex flex-wrap items-center gap-2">
                <h4 className="text-ui-label font-semibold text-ink">
                  {engine.label}
                </h4>
                {!available ? (
                  <Badge showLabel kind="attention" label="Unavailable" />
                ) : engine.installed ? (
                  <>
                    <Badge showLabel kind="ok" label="Installed" />
                    {version && (
                      <span className="text-ui-meta text-ink-muted">
                        {version}
                      </span>
                    )}
                  </>
                ) : engine.damaged ? (
                  <Badge showLabel kind="attention" label="Damaged" />
                ) : (
                  <Badge showLabel kind="idle" label="Not installed" />
                )}
              </div>
              <div className="flex shrink-0 items-center gap-2">
                {isBusy ? (
                  <Button size="sm" onClick={cancel}>
                    Stop
                  </Button>
                ) : engine.installed ||
                  engine.damaged ||
                  engine.update_version ? (
                  <>
                    <Button
                      size="sm"
                      onClick={() =>
                        install(
                          engine.id,
                          engine.update_version || engine.runtime_update
                            ? undefined
                            : engine.label,
                        )
                      }
                      disabled={actionBlocked || !available}
                    >
                      {engine.update_version
                        ? `Update to ${engine.update_version}`
                        : engine.runtime_update
                          ? `Update (~${engine.est_download_mb} MB)`
                          : "Repair"}
                    </Button>
                    {allowUninstall && (
                      <Button
                        size="sm"
                        onClick={() => uninstall(engine.id)}
                        disabled={actionBlocked}
                      >
                        Uninstall
                      </Button>
                    )}
                  </>
                ) : (
                  <Button
                    size="sm"
                    variant="primary"
                    onClick={() => install(engine.id)}
                    disabled={actionBlocked || !available}
                  >
                    Install (~{(engine.est_download_mb / 1000).toFixed(1)} GB)
                  </Button>
                )}
              </div>
            </div>

            {engine.id !== "paddleocr-vl-parser" ? (
              <p className="text-ui-meta text-ink-muted">
                {engine.description}
              </p>
            ) : (
              isWindows && (
                <p className="text-ui-meta text-ink-muted">
                  On supported computers, the graphics card is set up
                  automatically (up to 2 GB extra).
                </p>
              )
            )}

            {!available && engine.unavailable_reason && (
              <Notice tone="warning">{engine.unavailable_reason}</Notice>
            )}

            {engine.setup_message && !isBusy && (
              <Notice tone="warning" role="status">
                {engine.setup_message}
              </Notice>
            )}

            {engine.installed && engine.managed_stack_mb > 0 && (
              <p className="text-ui-meta text-ink-muted">
                Disk usage: {(engine.managed_stack_mb / 1000).toFixed(1)} GB
              </p>
            )}

            {uninstalling && isBusy ? (
              <p className="text-ui-meta text-ink-muted" role="status">
                Removing {engine.label}…
              </p>
            ) : (
              <>
                {(isBusy || (error && logLines.length > 0)) && (
                  <EngineInstallStatus
                    active={isBusy}
                    phases={phases}
                    download={download}
                    logLines={logLines}
                  />
                )}
                {isBusy && (
                  <p className="text-ui-meta text-ink-muted" role="status">
                    Installation continues in the background if you leave this
                    page.
                  </p>
                )}
              </>
            )}
          </section>
        );
      })}

      {refreshingStatus && engines.length === 0 && !engineStatusError && (
        <Skeleton label="Loading Full Parser status…" lines={2} />
      )}
      {!refreshingStatus && !engineStatusError && engines.length === 0 && (
        <p className="text-ui-meta text-ink-muted">
          The Full Parser isn’t available to install on this computer.
        </p>
      )}

      {engines.length > 0 && (
        <p className="text-ui-meta text-ink-muted">
          Installed in{" "}
          <Button
            variant="link"
            onClick={openPipelineDir}
            disabled={openingPipelineDir}
            aria-busy={openingPipelineDir || undefined}
          >
            ~/.pipeline/
          </Button>
          .
        </p>
      )}

      {repaired && (
        <p className="text-ui-meta text-ink-muted" role="status">
          {repaired} is checked and ready.
        </p>
      )}

      {error && (
        <Notice tone="error" role="alert">
          {error}
        </Notice>
      )}
    </div>
  );
}
