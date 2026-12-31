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
import { plural } from "../../lib/format";
import { router } from "../../lib/router";
import { confirmDialog } from "../DialogService";
import { SectionHeader, SettingsCard } from "../settings/controls";
import SyncConflicts from "./SyncConflicts";
import Button from "../../ui/Button";
import Fold from "../../ui/Fold";
import Notice from "../../ui/Notice";
import SectionHeading from "../../ui/SectionHeading";
import TextField from "../../ui/TextField";
import { dateTimeLabel } from "../../lib/time";

const changes = (count: number) => plural(count, "change");

/** How current another computer is, from its own last report. */
function currency(computer: SyncComputer) {
  const synced = dateTimeLabel(computer.syncedAt);
  if (computer.arriving)
    return `${changes(computer.arriving)} still arriving. Last synced ${synced}.`;
  return `Up to date as of ${synced}.${
    computer.outstanding
      ? ` It hasn’t received ${changes(computer.outstanding)} from this computer.`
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
              : "This folder already holds a Pipeline sync library. Join it only if it is your own, from another of your computers: this computer’s projects and conversations will merge with everything in it, and the other computers will see them. To share a project with a coauthor, use Git or Share project in the project’s settings.",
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
          { title: `Forget “${name}”?`, confirmLabel: "Forget computer" },
        )
      )
        await forgetSyncComputer(id);
    });
  const resumeLayout = async (device?: SyncDevice) => {
    if (
      !(await confirmDialog(
        device
          ? "Opens the files, conversation tabs and window layout from that computer. You can undo this."
          : "Brings back the files, conversation tabs and layout this computer had before.",
        device
          ? {
              title: `Resume where you left off on “${device.deviceName}”?`,
              confirmLabel: "Resume",
            }
          : {
              title: "Restore the previous window layout?",
              confirmLabel: "Restore layout",
            },
      ))
    )
      return;
    setRestoring(true);
    try {
      flushDrafts();
      if (device) {
        const layout = await dropboxSyncClient.version(device.versionId);
        // Settings closed while the layout was loading: don't change a
        // window the user has already moved on to.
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
  // Shown wherever a folder is chosen: enabling, and Reconnect folder.
  const coauthorWarning = (
    <p className="text-ui-meta text-warning">
      Don’t share this folder with a coauthor. It holds your whole library.
    </p>
  );
  const nameField = (
    <TextField
      label="This computer’s name"
      value={name}
      maxLength={120}
      onChange={(event) => setName(event.target.value)}
      placeholder="e.g. Office desktop"
      disabled={disabled}
    />
  );
  const howItWorks = (
    <Button
      variant="link"
      onClick={() => void router.navigate({ page: "help", section: "backup" })}
    >
      How sync works
    </Button>
  );
  return (
    <SettingsCard id="dropbox-sync">
      <SectionHeader
        title="Dropbox sync"
        description={
          config
            ? undefined
            : "Keeps projects, notes and conversations current on your other computers. Choose the same Dropbox folder on each one."
        }
      />
      <div className="mt-3 space-y-3 text-ui-label">
        {config ? (
          <>
            <div className="space-y-1">
              <p role="status">
                {config.enabled
                  ? "Sync is on."
                  : "Sync is paused on this computer."}{" "}
                {config.lastSyncAt
                  ? `Last synced ${dateTimeLabel(config.lastSyncAt)}.`
                  : "Not synced yet."}
              </p>
              <p className="break-all text-ui-meta text-ink-muted">
                Folder: {displayPath(config.folder)}
              </p>
            </div>
            <div className="flex flex-wrap gap-2">
              <Button
                disabled={disabled || !config.enabled}
                onClick={() => void attempt(() => runDropboxSync())}
              >
                {busy ? "Syncing…" : "Sync now"}
              </Button>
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
            </div>
          </>
        ) : (
          <>
            {nameField}
            {coauthorWarning}
            <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
              <Button
                disabled={disabled || !name.trim() || !status}
                onClick={() => void choose()}
              >
                Enable Dropbox sync…
              </Button>
              {howItWorks}
            </div>
          </>
        )}
        {(localError || error) && (
          <Notice
            tone="error"
            role="alert"
            title="Couldn’t sync with Dropbox."
            action={
              !config && (
                <Button
                  size="sm"
                  disabled={disabled}
                  onClick={() => void refreshDropboxSync()}
                >
                  Refresh status
                </Button>
              )
            }
          >
            <p>{localError || error}</p>
          </Notice>
        )}
        {!!status?.unpublished && (
          <p>
            {busy
              ? `Writing changes to Dropbox: ${status.unpublished} left.`
              : `${changes(status.unpublished)} saved on this computer and not yet written to Dropbox. Choose Sync now when the folder is available.`}
          </p>
        )}
        {!!status?.progress?.length && (
          <div role="status" className="space-y-1">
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
          <div className="space-y-2">
            <p role="status">
              Some records are waiting for complete files or linked records.
              Your current data is kept.
            </p>
            <Fold
              title="Pending records"
              detail={status.pending.length.toLocaleString()}
            >
              <ul className="list-inside list-disc">
                {status.pending.map((message, index) => (
                  <li key={index}>{message}</li>
                ))}
              </ul>
            </Fold>
          </div>
        )}
        {status && (
          <SyncConflicts
            conflicts={status.conflicts}
            count={status.conflictCount}
            deviceId={config?.deviceId}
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
            <SectionHeading level={3} look="label" id="dropbox-sync-computers">
              Your other computers
            </SectionHeading>
            {others.map(({ id, name, detail, layout }) => (
              <div
                key={id}
                className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2"
              >
                <span className="min-w-0">
                  <span className="break-words font-medium">{name}</span>
                  <span className="block text-ui-meta text-ink-muted">
                    {detail}
                  </span>
                </span>
                <span className="flex flex-wrap gap-2">
                  {layout && (
                    <Button
                      size="sm"
                      disabled={disabled}
                      aria-label={`Resume where you left off on ${name}`}
                      onClick={() => void attempt(() => resumeLayout(layout))}
                    >
                      Resume where you left off
                    </Button>
                  )}
                  <Button
                    size="sm"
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
            Restore previous window layout
          </Button>
        )}
        <div>
          {config && (
            <Fold title="Manage sync">
              <div className="flex flex-wrap items-end gap-2">
                <div className="min-w-48 flex-1">{nameField}</div>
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
                    Save name
                  </Button>
                )}
              </div>
              {coauthorWarning}
              <div className="flex flex-wrap gap-2">
                <Button
                  disabled={disabled}
                  tooltip="Use this if you moved or renamed your Dropbox folder"
                  onClick={() => void choose(true)}
                >
                  Reconnect folder…
                </Button>
                <Button disabled={disabled} onClick={() => void stop()}>
                  Stop syncing on this computer…
                </Button>
                <Button
                  disabled={disabled}
                  onClick={() => void refreshDropboxSync()}
                >
                  Refresh status
                </Button>
              </div>
            </Fold>
          )}
          <Fold title="What sync includes">
            <div className="text-ink-muted">
              <h3 className="font-medium text-ink">Syncs</h3>
              <ul className="list-inside list-disc">
                <li>Projects, documents, notes and action items</li>
                <li>References and assistant locks</li>
                <li>Finished conversations</li>
                <li>Window layout</li>
              </ul>
            </div>
            <div className="text-ink-muted">
              <h3 className="font-medium text-ink">Stays on this computer</h3>
              <ul className="list-inside list-disc">
                <li>Project folders and Git repositories</li>
                <li>Reviews and automations</li>
                <li>Comments on documents, claims and evidence</li>
                <li>Command results and their figures</li>
                <li>Each project’s field and conventions</li>
                <li>Assistant profiles, saved commands and About you</li>
                <li>Files from conversations without a project</li>
                <li>Sign-ins, permissions and unsent messages</li>
              </ul>
            </div>
            <p>
              Check in Dropbox that uploads have finished before you switch
              computers.
            </p>
            {config && howItWorks}
          </Fold>
        </div>
      </div>
    </SettingsCard>
  );
}
