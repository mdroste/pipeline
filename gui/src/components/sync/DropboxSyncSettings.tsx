import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  configureDropboxSync,
  refreshDropboxSync,
  runDropboxSync,
  useDropboxSync,
} from "../../hooks/useDropboxSync";
import {
  dropboxSyncClient,
  isExistingLibrary,
  type SyncDevice,
} from "../../lib/dropboxSyncClient";
import {
  captureSyncLayout,
  hasSyncLayoutBackup,
  restoreSyncLayout,
  undoSyncLayout,
} from "../../lib/syncWorkspaceLayout";
import { flushDrafts } from "../../lib/flushDrafts";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { displayPath } from "../../lib/displayPath";
import { router } from "../../lib/router";
import { confirmDialog } from "../DialogService";
import SyncConflicts from "./SyncConflicts";
import { button, input } from "../../ui/classes";

// Sync work started here lives in the shared sync store and finishes even if
// Settings closes, so none of it counts as unsaved Settings changes.
export default function DropboxSyncSettings() {
  const { status, busy, error } = useDropboxSync();
  const [name, setName] = useState("");
  const [localError, setLocalError] = useState("");
  const [restoring, setRestoring] = useState(false);
  const [backup, setBackup] = useState(hasSyncLayoutBackup);
  const config = status?.config;
  useEffect(() => {
    if (config) setName(config.deviceName);
  }, [config?.deviceId, config?.deviceName]);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  const attempt = async (work: () => Promise<unknown>) => {
    try {
      setLocalError("");
      await work();
    } catch (cause) {
      setLocalError(workbenchErrorMessage(cause));
    }
  };
  const choose = (reconnect = false) =>
    attempt(async () => {
      const folder = await open({
        title: reconnect
          ? "Choose the Dropbox folder that now holds Pipeline Sync"
          : "Choose your local Dropbox folder",
        directory: true,
        multiple: false,
      });
      if (typeof folder !== "string") return;
      const request = {
        folder,
        deviceName: name.trim() || config?.deviceName || "",
        enabled: true,
      };
      try {
        await configureDropboxSync(request);
      } catch (cause) {
        if (!isExistingLibrary(cause)) throw cause;
        if (
          !(await confirmDialog(
            reconnect
              ? "This folder has a different library identity but shares verified revisions with this computer. If two computers upgraded the same library separately, confirm that this is your own library to reconnect and merge your changes."
              : "This folder already holds a Pipeline sync library. Join it only if it is your own, from another of your computers: this computer's projects and conversations will merge with everything in it, and the other computers will see them. To share a project with a coauthor, use Git or Share project in the project's settings.",
            {
              title: reconnect
                ? "Reconnect this sync library?"
                : "Join this sync library?",
              confirmLabel: reconnect
                ? "Reconnect my library"
                : "Join my library",
            },
          ))
        )
          return;
        await configureDropboxSync({ ...request, joinExisting: true });
      }
      await runDropboxSync();
    });
  const resumeLayout = async (device?: SyncDevice) => {
    if (
      !(await confirmDialog(
        device
          ? `Resume the open files, conversation tabs, and project layout from ${device.deviceName}? Your current layout will be saved so you can undo this.`
          : "Restore the workspace layout that was on this computer before your last resume?",
        { title: "Resume workspace", confirmLabel: "Resume" },
      ))
    )
      return;
    setRestoring(true);
    try {
      flushDrafts();
      if (device) {
        const layout = await dropboxSyncClient.version(device.versionId);
        // Settings closed while the layout was loading: don't change a
        // workspace the user has already moved on to.
        if (!mounted.current) return;
        restoreSyncLayout(layout);
      } else undoSyncLayout();
      setBackup(hasSyncLayoutBackup());
      const layout = captureSyncLayout();
      await router.navigate({
        page: "workspace",
        surface: "project",
        projectId: layout["pipeline.workspace.workspaceId"] || undefined,
        sessionId: layout["pipeline.workspace.sessionId"] || undefined,
      });
    } finally {
      if (mounted.current) setRestoring(false);
    }
  };
  const disabled = busy || restoring;
  return (
    <section
      id="dropbox-sync"
      tabIndex={-1}
      className="settings-card settings-anchor"
      aria-labelledby="dropbox-sync-heading"
    >
      <h2 id="dropbox-sync-heading" className="text-base font-semibold">
        Dropbox sync
      </h2>
      <p className="mt-1 text-sm text-ink-muted">
        Keep projects, saved documents, notes, conversations, and workspace
        layouts available on your other computers. Choose the same Dropbox
        folder on each computer. Pipeline creates a separate “Pipeline Sync”
        folder inside it.
      </p>
      <p className="mt-2 text-sm text-ink-muted">
        Sync is for your own computers. It shares your whole library, so don't
        share its folder with a coauthor; use Git or Share project instead.
      </p>
      <p className="mt-2 text-xs text-ink-muted">
        Use the Dropbox desktop app and make the sync folder available offline.
        Sign-ins, permissions, running jobs, unsent messages, and unsaved file
        buffers stay on this computer. Sync files contain your research and
        conversation text.
      </p>
      <div className="mt-4 space-y-3">
        <label className="block text-sm">
          This computer's name
          <input
            className={`${input} mt-1 block w-full`}
            value={name}
            maxLength={120}
            onChange={(event) => setName(event.target.value)}
            placeholder="e.g. Office desktop"
            disabled={disabled}
          />
        </label>
        {config && (
          <p className="break-all text-xs text-ink-muted">
            Folder: {displayPath(config.folder)}
          </p>
        )}
        <div className="flex flex-wrap gap-2">
          {!config ? (
            <button
              type="button"
              className={button}
              disabled={disabled || !name.trim() || !status}
              onClick={() => void choose()}
            >
              Enable Dropbox sync…
            </button>
          ) : (
            <>
              <button
                type="button"
                className={button}
                disabled={disabled}
                onClick={() =>
                  void attempt(async () => {
                    await configureDropboxSync({
                      folder: null,
                      deviceName: name.trim() || config.deviceName,
                      enabled: !config.enabled,
                    });
                    if (!config.enabled) await runDropboxSync();
                  })
                }
              >
                {config.enabled ? "Pause sync" : "Resume sync"}
              </button>
              <button
                type="button"
                className={button}
                disabled={disabled || !config.enabled}
                onClick={() => void attempt(() => runDropboxSync())}
              >
                {busy ? "Syncing…" : "Sync now"}
              </button>
              <button
                type="button"
                className={button}
                disabled={disabled}
                title="Use this if you moved or renamed your Dropbox folder"
                onClick={() => void choose(true)}
              >
                Reconnect folder…
              </button>
              {name.trim() && name.trim() !== config.deviceName && (
                <button
                  type="button"
                  className={button}
                  disabled={disabled}
                  onClick={() =>
                    void attempt(() =>
                      configureDropboxSync({
                        folder: null,
                        deviceName: name.trim(),
                        enabled: config.enabled,
                      }),
                    )
                  }
                >
                  Save device name
                </button>
              )}
            </>
          )}
          <button
            type="button"
            className={button}
            disabled={disabled}
            onClick={() => void refreshDropboxSync()}
          >
            Refresh status
          </button>
        </div>
        {config && (
          <p role="status" className="text-xs text-ink-muted">
            {config.enabled
              ? "Background sync checks every 30 seconds while Pipeline is idle."
              : "Sync is paused on this computer."}
            {config.lastSyncAt &&
              ` Last local sync: ${new Date(config.lastSyncAt).toLocaleString()}.`}{" "}
            Dropbox's upload/download status is shown in Dropbox.
          </p>
        )}
        {(localError || error) && (
          <p role="alert" className="text-sm text-danger">
            {localError || error}
          </p>
        )}
        {!!status?.unpublished && (
          <p className="text-sm">
            {status.unpublished} changes are saved locally and waiting to be
            written to Dropbox. Retry Sync now when the folder is available.
          </p>
        )}
        {!!status?.pending.length && (
          <div role="status" className="space-y-1 text-sm">
            <p>
              Some records are waiting for complete files or linked records.
              Your current data is kept.
            </p>
            <details>
              <summary className="cursor-pointer">Show pending records</summary>
              <ul className="list-inside list-disc">
                {status.pending.map((message, index) => (
                  <li key={index}>{message}</li>
                ))}
              </ul>
            </details>
          </div>
        )}
        {status && (
          <SyncConflicts
            conflicts={status.conflicts}
            count={status.conflictCount}
            disabled={disabled || !config?.enabled}
            onResolve={(resolution) => runDropboxSync(resolution)}
          />
        )}
        {!!status?.devices.filter(
          (device) => device.deviceId !== config?.deviceId,
        ).length && (
          <section
            className="space-y-2 border-t border-line pt-4"
            aria-label="Other computers"
          >
            <h3 className="text-sm font-semibold">
              Resume another computer's workspace
            </h3>
            {status.devices
              .filter((device) => device.deviceId !== config?.deviceId)
              .map((device) => (
                <div
                  key={device.versionId}
                  className="flex items-center justify-between gap-3 text-sm"
                >
                  <span>
                    {device.deviceName}
                    <span className="block text-xs text-ink-muted">
                      {new Date(device.createdAt).toLocaleString()}
                    </span>
                  </span>
                  <button
                    type="button"
                    className={button}
                    disabled={disabled}
                    onClick={() => void attempt(() => resumeLayout(device))}
                  >
                    Resume workspace
                  </button>
                </div>
              ))}
          </section>
        )}
        {backup && (
          <button
            type="button"
            className={button}
            disabled={disabled}
            onClick={() => void attempt(() => resumeLayout())}
          >
            Undo workspace resume
          </button>
        )}
        <details className="text-xs leading-5 text-ink-muted">
          <summary className="cursor-pointer">
            Project folders and what sync includes
          </summary>
          <p className="mt-2">
            Pipeline sync carries project metadata, saved document contents,
            notes, action items, bibliography records, completed conversation
            history, and per-device workspace layouts. Keep your editable source
            files in ordinary Dropbox project folders and attach each local copy
            in Project settings. Project folders, Git repositories, review
            working copies, executable profiles, approvals, automations, and
            provider sessions are not copied by this feature. Continuing a
            synced chat starts a local provider session.
          </p>
          <p className="mt-2">
            Concurrent records are kept for review. Permanent deletions require
            attention; use Archive to hide a project or conversation everywhere.
            Wait for Dropbox to finish uploading before switching computers.
            Saved documents and LaTeX source folders up to 256 MiB per file are
            supported. A record that can't be copied, or a damaged file in the
            Dropbox folder, is listed under pending records while everything
            else keeps syncing.
          </p>
          <p className="mt-2">
            If you move or rename your Dropbox folder, choose Reconnect folder
            and pick its new location. Pipeline checks that it holds this
            library before using it. Use the same version of Pipeline on every
            computer that shares a sync folder.
          </p>
        </details>
      </div>
    </section>
  );
}
