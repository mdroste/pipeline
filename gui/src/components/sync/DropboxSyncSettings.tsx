import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  configureDropboxSync,
  forgetSyncComputer,
  refreshDropboxSync,
  runDropboxSync,
  stopDropboxSync,
  useDropboxSync,
} from "../../hooks/useDropboxSync";
import {
  dropboxSyncClient,
  isExistingLibrary,
  type SyncComputer,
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
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import TextField from "../../ui/TextField";
import Tooltip from "../../ui/Tooltip";
import { dateTimeLabel } from "../../lib/time";

const changes = (count: number) => `${count} change${count === 1 ? "" : "s"}`;

/** How current another computer is, from its own last report. */
function currency(computer: SyncComputer) {
  const synced = dateTimeLabel(computer.syncedAt);
  if (computer.arriving)
    return `${changes(computer.arriving)} still arriving. Last synced ${synced}.`;
  return `Up to date as of ${synced}.${
    computer.outstanding
      ? ` It hasn't received ${changes(computer.outstanding)} from this computer.`
      : ""
  }`;
}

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
  const stop = () =>
    attempt(async () => {
      if (
        await confirmDialog(
          "Projects and conversations on this computer stay here, and the Pipeline Sync folder stays in Dropbox for your other computers. If you set up sync again, records that changed in the meantime are shown for you to review.",
          {
            title: "Stop syncing on this computer?",
            confirmLabel: "Stop syncing",
          },
        )
      )
        await stopDropboxSync();
    });
  const forget = (id: string, name: string) =>
    attempt(async () => {
      if (
        await confirmDialog(
          "Use this for a computer you no longer sync. What it sent stays here. If it syncs again, it returns to the list.",
          { title: `Forget ${name}?`, confirmLabel: "Forget" },
        )
      )
        await forgetSyncComputer(id);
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
  // A computer running an earlier version sends its layout but no report.
  const reports = status?.computers ?? [];
  const layouts = (status?.devices ?? []).filter(
    (device) => device.deviceId !== config?.deviceId,
  );
  const others = [
    ...reports.map((computer) => ({
      id: computer.deviceId,
      name: computer.deviceName,
      detail: currency(computer),
      layout: layouts.find((device) => device.deviceId === computer.deviceId),
    })),
    ...layouts
      .filter((device) =>
        reports.every((computer) => computer.deviceId !== device.deviceId),
      )
      .map((device) => ({
        id: device.deviceId,
        name: device.deviceName,
        detail: `Last seen ${dateTimeLabel(device.createdAt)}.`,
        layout: device,
      })),
  ];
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
        folder inside it. If another computer already syncs, wait until Dropbox
        shows that folder on this one.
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
        <TextField
          label="This computer's name"
          value={name}
          maxLength={120}
          onChange={(event) => setName(event.target.value)}
          placeholder="e.g. Office desktop"
          disabled={disabled}
          inputClassName="w-full"
        />
        {config && (
          <p className="break-all text-xs text-ink-muted">
            Folder: {displayPath(config.folder)}
          </p>
        )}
        <div className="flex flex-wrap gap-2">
          {!config ? (
            <Button
              disabled={disabled || !name.trim() || !status}
              onClick={() => void choose()}
            >
              Enable Dropbox sync…
            </Button>
          ) : (
            <>
              <Button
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
              </Button>
              <Button
                disabled={disabled || !config.enabled}
                onClick={() => void attempt(() => runDropboxSync())}
              >
                {busy ? "Syncing…" : "Sync now"}
              </Button>
              <Tooltip label="Use this if you moved or renamed your Dropbox folder">
                <Button disabled={disabled} onClick={() => void choose(true)}>
                  Reconnect folder…
                </Button>
              </Tooltip>
              <Button disabled={disabled} onClick={() => void stop()}>
                Stop syncing on this computer…
              </Button>
              {name.trim() && name.trim() !== config.deviceName && (
                <Button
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
                </Button>
              )}
            </>
          )}
          <Button disabled={disabled} onClick={() => void refreshDropboxSync()}>
            Refresh status
          </Button>
        </div>
        {config && (
          <p role="status" className="text-xs text-ink-muted">
            {!config.enabled && "Sync is paused on this computer. "}
            {config.lastSyncAt &&
              `Last synced ${dateTimeLabel(config.lastSyncAt)}. `}
            Check in Dropbox that uploads have finished before you switch
            computers.
          </p>
        )}
        {(localError || error) && (
          <Notice tone="error" role="alert" title="Couldn't sync with Dropbox.">
            <p>{localError || error}</p>
          </Notice>
        )}
        {!!status?.unpublished && (
          <p className="text-sm">
            {busy
              ? `Writing changes to Dropbox: ${status.unpublished} left.`
              : `${changes(status.unpublished)} saved on this computer and not yet written to Dropbox. Choose Sync now when the folder is available.`}
          </p>
        )}
        {!!status?.progress?.length && (
          <div role="status" className="space-y-1 text-sm">
            <p>
              Sync is still catching up. The next syncs continue where this one
              stopped.
            </p>
            <ul className="list-inside list-disc text-ink-muted">
              {status.progress.map((message, index) => (
                <li key={index}>{message}</li>
              ))}
            </ul>
          </div>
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
            onDeleted={() => runDropboxSync()}
          />
        )}
        {!!config && !!others.length && (
          <section
            className="space-y-2 border-t border-line pt-4"
            aria-labelledby="dropbox-sync-computers"
          >
            <h3 id="dropbox-sync-computers" className="text-sm font-semibold">
              Your other computers
            </h3>
            {others.map(({ id, name, detail, layout }) => (
              <div
                key={id}
                className="flex items-center justify-between gap-3 text-sm"
              >
                <span className="min-w-0">
                  <span className="break-words">{name}</span>
                  <span className="block text-xs text-ink-muted">{detail}</span>
                </span>
                <span className="flex shrink-0 gap-2">
                  {layout && (
                    <Button
                      disabled={disabled}
                      onClick={() => void attempt(() => resumeLayout(layout))}
                    >
                      Resume workspace
                    </Button>
                  )}
                  <Button
                    disabled={disabled || !config.enabled}
                    aria-label={`Forget ${name}`}
                    onClick={() => void forget(id, name)}
                  >
                    Forget…
                  </Button>
                </span>
              </div>
            ))}
          </section>
        )}
        {backup && (
          <Button
            disabled={disabled}
            onClick={() => void attempt(() => resumeLayout())}
          >
            Undo workspace resume
          </Button>
        )}
        <details className="text-xs leading-5 text-ink-muted">
          <summary className="cursor-pointer">
            Project folders and what sync includes
          </summary>
          <p className="mt-2">
            Pipeline sync carries project metadata, saved document contents,
            notes, action items, bibliography records, assistant file locks,
            completed conversation history, and per-device workspace layouts.
            Comments on passages and PDFs, claims and evidence, command results
            and their figures, each project's Field and conventions, assistant
            profiles, About you, and files made in conversations without a
            project stay on the computer where you made them. Keep your editable
            source files in ordinary Dropbox project folders and attach each
            local copy in Project settings. Project folders, Git repositories,
            review working copies, executable profiles, approvals, automations,
            and provider sessions are not copied by this feature. Continuing a
            synced chat starts a local provider session.
          </p>
          <p className="mt-2">
            Changes to different parts of the same record combine. Changes to
            the same part are kept for you to review, and so are permanent
            deletions. To hide something everywhere, delete the project (it
            moves to Deleted projects) or archive the conversation. Wait for
            Dropbox to finish uploading before switching computers. Saved
            documents and LaTeX source folders up to 256 MiB per file are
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
