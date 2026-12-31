import { flushDrafts } from "../lib/flushDrafts";
import { useEffect, useState, type ReactNode } from "react";
import { updateClient } from "../lib/updateClient";
import { listenNative } from "../lib/nativeEvents";
import {
  readOptionalPreference,
  writeOptionalPreference,
} from "../lib/optionalPreference";
import { open as openUrl } from "@tauri-apps/plugin-shell";
import Banner from "../ui/Banner";
import Button from "../ui/Button";
import Progress from "../ui/Progress";
import { BANNER_PRIORITY, useBannerTurn } from "./app/bannerSlot";
import type { UpdateInfo, UpdateInstallState } from "../lib/updateTypes";
import { couldnt, workbenchErrorMessage } from "../lib/workbenchError";

const DISMISS_KEY = "pipeline:update-dismissed-version";
const IDLE: UpdateInstallState = {
  phase: "idle",
  version: null,
  downloaded: 0,
  total: null,
  error: null,
};

/** The app-wide banner for an available, downloading, or failed update. */
export default function UpdateBanner({
  confirmRestart,
}: {
  /** Asks before a restart that would interrupt work. */
  confirmRestart: () => Promise<boolean>;
}) {
  const [info, setInfo] = useState<UpdateInfo | null>(null);
  const [install, setInstall] = useState<UpdateInstallState>(IDLE);

  const [dismissed, setDismissed] = useState(() =>
    readOptionalPreference(DISMISS_KEY),
  );
  /** Closing a finished download hides the banner until Pipeline next starts. */
  const [postponed, setPostponed] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    let heardEvent = false;
    let heardInstall = false;
    const stops: (() => void)[] = [];
    const keep = (stop: () => void) => {
      if (cancelled) stop();
      else stops.push(stop);
    };
    const offer = (result: UpdateInfo | null | undefined) => {
      if (cancelled || !result?.update_available) return;
      setInfo(result);
    };
    // The backend checks GitHub on its own schedule; mounting only reads the
    // saved result, after the listeners are active so no event is missed.
    Promise.all([
      listenNative("update-available", (event) => {
        heardEvent = true;
        offer(event.payload);
      }).then(keep),
      listenNative("update-install", (event) => {
        heardInstall = true;
        if (event.payload.phase !== "idle") setPostponed(false);
        setInstall(event.payload);
      }).then(keep),
    ])
      .catch(() => {})
      .then(() => {
        if (cancelled) return;
        void updateClient
          .installState()
          .then((saved) => {
            if (!cancelled && !heardInstall && saved) setInstall(saved);
          })
          .catch(() => {});
        return updateClient.status();
      })
      .then((status) => {
        // A live event is never replaced by an older saved result.
        if (!cancelled && status && !heardEvent) offer(status.info);
      })
      .catch(() => {
        // Silent on failure — don't nag the user offline.
      });
    return () => {
      cancelled = true;
      for (const stop of stops) stop();
    };
  }, []);

  const offered =
    info !== null && info.latest !== dismissed && !postponed ? info : null;
  const shown = useBannerTurn(
    "update",
    install.phase === "failed"
      ? {
          priority: BANNER_PRIORITY.updateFailed,
          label: "Couldn’t install the update",
        }
      : install.phase === "ready"
        ? { priority: BANNER_PRIORITY.updateReady, label: "Update ready" }
        : install.phase !== "idle"
          ? {
              priority: BANNER_PRIORITY.updateProgress,
              label: "Installing an update",
            }
          : offered
            ? {
                priority: BANNER_PRIORITY.updateAvailable,
                label: "Update available",
              }
            : null,
  );
  if ((install.phase === "idle" && !offered) || !shown) return null;

  const openPage = async (url: string) => {
    setActionError(null);
    try {
      await openUrl(url);
    } catch (error) {
      setActionError(couldnt("open the release page", error));
    }
  };

  const runCommand = async (command: () => Promise<void>) => {
    setActionError(null);
    try {
      if (command === updateClient.restart) flushDrafts();
      await command();
    } catch (error) {
      setActionError(workbenchErrorMessage(error));
    }
  };

  const startInstall = () => runCommand(updateClient.startInstall);
  const stopInstall = () => runCommand(updateClient.cancelInstall);

  const restart = async () => {
    if (await confirmRestart()) await runCommand(updateClient.restart);
  };

  const later = async () => {
    setPostponed(true);
    await stopInstall();
  };

  // Storage that refuses the write must not keep the banner open: it then
  // stays closed until Pipeline next starts.
  const dismiss = () => {
    if (info) {
      writeOptionalPreference(DISMISS_KEY, info.latest);
      setDismissed(info.latest);
    }
    void stopInstall();
  };

  const version = install.version ?? info?.latest ?? "";
  const percent =
    install.total && install.total > 0
      ? Math.min(100, Math.round((install.downloaded / install.total) * 100))
      : null;
  const browserDownload = info ? (info.download_url ?? info.release_url) : null;

  let summary: ReactNode;
  let actions: ReactNode;
  let onDismiss: (() => void) | undefined;
  if (install.phase === "downloading") {
    summary = (
      <>
        <span className="ui-banner-title">Downloading version {version}…</span>
        {percent !== null && <span aria-hidden="true"> {percent}%</span>}
      </>
    );
    actions = (
      <>
        {percent !== null && (
          <Progress
            label="Update download"
            value={percent}
            className="w-32 shrink-0"
          />
        )}
        <Button size="sm" onClick={() => void stopInstall()}>
          Stop
        </Button>
      </>
    );
  } else if (install.phase === "ready") {
    summary = (
      <>
        <span className="ui-banner-title">Version {version} is ready.</span>{" "}
        Pipeline will restart to finish installing it.
      </>
    );
    actions = (
      <Button variant="primary" size="sm" onClick={() => void restart()}>
        Restart now
      </Button>
    );
    onDismiss = () => void later();
  } else if (install.phase === "installing") {
    summary = (
      <span className="ui-banner-title">
        Installing version {version}… Pipeline will restart.
      </span>
    );
  } else if (install.phase === "failed") {
    summary = (
      <span role="alert">
        <span className="ui-banner-title">
          {version
            ? `Couldn’t install version ${version}.`
            : "Couldn’t install the update."}
        </span>{" "}
        {install.error}
      </span>
    );
    actions = (
      <>
        <Button variant="primary" size="sm" onClick={() => void startInstall()}>
          Retry
        </Button>
        {browserDownload && (
          <Button size="sm" onClick={() => void openPage(browserDownload)}>
            Download instead
          </Button>
        )}
      </>
    );
    onDismiss = dismiss;
  } else if (offered) {
    summary = (
      <span className="ui-banner-title">
        Version {offered.latest} is available.
      </span>
    );
    actions = (
      <>
        {offered.can_install ? (
          <Button
            variant="primary"
            size="sm"
            onClick={() => void startInstall()}
          >
            Install
          </Button>
        ) : (
          <Button
            variant="primary"
            size="sm"
            onClick={() =>
              void openPage(offered.download_url ?? offered.release_url)
            }
          >
            Download
          </Button>
        )}
        <Button size="sm" onClick={() => void openPage(offered.release_url)}>
          Release notes
        </Button>
      </>
    );
    onDismiss = dismiss;
  }

  return (
    <Banner
      tone={install.phase === "failed" ? "warning" : "neutral"}
      actions={actions}
      onDismiss={onDismiss}
    >
      {/* A failure explains itself, so it wraps rather than being cut off. */}
      {summary}
      {actionError && (
        <span role="alert" className="block text-ui-meta text-danger">
          {actionError}
        </span>
      )}
    </Banner>
  );
}
