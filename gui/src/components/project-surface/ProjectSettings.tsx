import AgentFileLocks from "./AgentFileLocks";
import { displayPath } from "../../lib/displayPath";
import { documentType } from "../../lib/documentTypes";
import { currentManuscript } from "../../lib/project-overview/manuscript";
import { useEffect, useRef, useState } from "react";
import useReopenCount from "../../hooks/useReopenCount";
import {
  remoteLabel,
  remoteSummary,
  repositoryClient,
  type RepositoryStatus,
} from "../../lib/repositoryClient";
import "./ProjectHome.css";
import EarlierRecords from "./EarlierRecords";
import ProjectFolders from "./ProjectFolders";
import type { ProjectFolder } from "../../lib/projectFolders";
import ProjectConnections from "./ProjectConnections";
import ProjectSnapshots from "./ProjectSnapshots";
import ProjectChecks from "./ProjectChecks";
import ProjectAssistantAccess from "./ProjectAssistantAccess";
import { plural } from "../../lib/format";
import { dateTimeLabel } from "../../lib/time";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import SaveFeedback from "../SaveFeedback";
import Button from "../../ui/Button";
import Checkbox from "../../ui/Checkbox";
import Field from "../../ui/Field";
import Fold from "../../ui/Fold";
import Notice from "../../ui/Notice";
import Select from "../../ui/Select";
import TextField from "../../ui/TextField";
import { useEarlierVersionDates } from "./useEarlierVersionDates";
import useSaveFeedback from "./useSaveFeedback";
import {
  Card,
  muted,
  earlierVersionLabel,
  versionLabel,
  type SurfaceApi,
} from "./shared";

// Why the inventory holds no hash for a file; an unknown status shows as is.
const fileStatusLabels: Record<string, string> = {
  unavailable: "could not be read",
  unsupported: "not a regular file",
  unhashed_large_file: "larger than 32 MB, not read",
  unhashed_capture_limit: "not read, the 256 MB limit for one pass was reached",
};

const pathLines = (text: string) =>
  text
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);

/** Saves one of the project's settings and tells how it went, for the control
 * that changed it. The project's store still does the saving. */
function useSettingSave(saveSettings: SurfaceApi["saveSettings"]) {
  const { feedback, run } = useSaveFeedback();
  // Retry starts from the settings as they are then, not as they were.
  const latest = useRef(saveSettings);
  latest.current = saveSettings;
  const save = (patch: Parameters<SurfaceApi["saveSettings"]>[0]) =>
    void run(async () => {
      let failure: unknown = null;
      await latest.current(patch, (cause) => (failure = cause));
      if (failure) throw failure;
    });
  return { feedback, save };
}

export type ProjectSettingsSection =
  | "assistants"
  | "documents"
  | "folder"
  | "exclusions"
  /** What one further folder has settings for. */
  | "files"
  | "repository"
  | "records";

export default function ProjectSettings({
  data,
  workspace,
  act,
  saveSettings,
  workspaceId,
  reportError,
  watch,
  setWatch,
  onImportPaper,
  onAttachFolder,
  section,
  active = true,
  onChanged,
  folders = [],
  onShowFolder,
  ...api
}: SurfaceApi & {
  /** Makes Files and Changes show one of the folders. */
  onShowFolder?: (id: string) => void;
  /** The project's folders, when this shows a project. */
  folders?: ProjectFolder[];
  /** False while this retained view is hidden; showing it again reloads Git. */
  active?: boolean;
  watch: boolean;
  setWatch: (value: boolean) => void;
  onImportPaper: (folder: boolean) => void;
  onAttachFolder: () => void;
  /** One bounded section, for a view that shows only part of the page. */
  section?: ProjectSettingsSection;
  /** Reloads project data after a write other views show, such as new notes. */
  onChanged?: () => void;
}) {
  const show = (name: ProjectSettingsSection) =>
    !section ||
    section === name ||
    (section === "files" &&
      ["folder", "exclusions", "repository"].includes(name));
  const [ignoreDraft, setIgnoreDraft] = useState(() =>
    data.settings.body.ignoredPaths.join("\n"),
  );
  const previousSettings = useRef(data.settings.body);
  useEffect(() => {
    // Refresh the draft while it still matches the last saved value, without
    // replacing local edits.
    const previous = previousSettings.current;
    const current = data.settings.body;
    setIgnoreDraft((draft) =>
      pathLines(draft).join("\n") === previous.ignoredPaths.join("\n")
        ? current.ignoredPaths.join("\n")
        : draft,
    );
    previousSettings.current = current;
  }, [data.settings.body]);
  const ignored = pathLines(ignoreDraft);
  const ignoredChanged =
    ignored.join("\n") !== data.settings.body.ignoredPaths.join("\n");
  const primary = useSettingSave(saveSettings);
  const reference = useSettingSave(saveSettings);
  const exclusions = useSettingSave(saveSettings);
  // Local Git state of the attached folder; null when it is not a repository.
  const [repository, setRepository] = useState<RepositoryStatus | null>(null);
  const [checking, setChecking] = useState(false);
  const root = workspace?.root ?? null;
  // The view stays mounted while the user selects a remote in Version
  // control, so Git status reloads each time it is shown again, and after a
  // failed connection.
  const repositoryVisible = active && show("repository");
  const reopened = useReopenCount(active);
  const [repositoryReload, setRepositoryReload] = useState(0);
  const repositoryFor = useRef<string | null>(null);
  useEffect(() => {
    let stale = false;
    const key = JSON.stringify([workspaceId, root]);
    if (repositoryFor.current !== key) {
      repositoryFor.current = key;
      setRepository(null);
    }
    if (root && repositoryVisible)
      void Promise.resolve()
        .then(() => repositoryClient.status(workspaceId))
        .then((status) => {
          if (!stale) setRepository(status);
        })
        .catch(() => undefined);
    return () => {
      stale = true;
    };
  }, [workspaceId, root, repositoryReload, repositoryVisible]);
  const checkRemote = async () => {
    setChecking(true);
    try {
      setRepository(await repositoryClient.fetch(workspaceId));
    } catch (cause) {
      reportError(workbenchErrorMessage(cause));
    } finally {
      setChecking(false);
    }
  };
  const versions = data.papers.filter(
    (p) => p.revision && documentType(p.paper) === "paper" && !p.paper.archived,
  );
  const mainVersion = data.settings.body.manuscriptRevisionId;
  const earlier =
    mainVersion && !data.papers.some((p) => p.revision?.id === mainVersion)
      ? [mainVersion]
      : [];
  const earlierDates = useEarlierVersionDates(workspaceId, earlier);
  const inventory = data.inventory?.body;
  // Online-only files are counted in one line of `warnings` instead.
  const unreadable =
    inventory?.files.filter((f) => !f.hash && f.status !== "online_only") ?? [];
  const documents = show("documents") && (
    <Card title="Documents">
      <div className="flex flex-wrap gap-2">
        <Button onClick={() => onImportPaper(false)}>Add document</Button>
        <Button onClick={() => onImportPaper(true)}>Import LaTeX folder</Button>
      </div>
      {!versions.length && (
        <p className={muted}>No paper selected. A paper is optional.</p>
      )}
      <div>
        <Field label="Primary manuscript">
          {(field) => (
            <Select
              id={field.id}
              labelledBy={field.labelId}
              value={
                currentManuscript(data).chosen
                  ? (currentManuscript(data).paper?.paper.id ?? "")
                  : ""
              }
              options={[
                { value: "", label: "Not chosen" },
                ...versions.map((p) => ({
                  value: p.paper.id,
                  label: p.paper.title,
                })),
              ]}
              onChange={(id) => primary.save({ primaryDocumentId: id || null })}
            />
          )}
        </Field>
        <SaveFeedback {...primary.feedback} />
      </div>
      <div>
        <Field label="Reference version">
          {(field) => (
            <Select
              id={field.id}
              labelledBy={field.labelId}
              value={data.settings.body.manuscriptRevisionId ?? ""}
              options={[
                { value: "", label: "Not chosen" },
                ...versions.map((p) => ({
                  value: p.revision!.id,
                  label: versionLabel(p),
                })),
                ...earlier.map((id) => ({
                  value: id,
                  label: earlierVersionLabel(earlierDates[id]),
                })),
              ]}
              onChange={(id) =>
                reference.save({ manuscriptRevisionId: id || null })
              }
            />
          )}
        </Field>
        <SaveFeedback {...reference.feedback} />
      </div>
      <p className={muted}>
        The manuscript uses its latest saved version. The reference stays on the
        version you select.
      </p>
    </Card>
  );
  const repositoryStatus = show("repository") && repository && (
    <section className="space-y-2" aria-label="Version control status">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="font-semibold">Status</h3>
        {repository.remote && (
          <Button disabled={checking} onClick={() => void checkRemote()}>
            {checking
              ? "Checking…"
              : `Check ${remoteLabel(repository.remote)} for updates`}
          </Button>
        )}
      </div>
      <p className="text-ui-body">
        {repository.remote
          ? remoteSummary(repository.remote)
          : repository.destinationNeeded
            ? "No remote chosen"
            : "Local Git repository with no remote"}
        {repository.branch ? ` · branch ${repository.branch}` : ""}
      </p>
      <p className={muted}>
        {repository.upstream
          ? repository.fetchedAt
            ? `${repository.ahead} to push, ${repository.behind} to pull, as of ${dateTimeLabel(repository.fetchedAt)}.`
            : `${repository.ahead} to push and ${repository.behind} to pull. Not checked against the remote yet.`
          : "This branch does not track a remote branch."}{" "}
        {repository.changed + repository.untracked > 0 &&
          `${repository.changed} uncommitted and ${repository.untracked} untracked files.`}
      </p>
    </section>
  );
  const versionControl = show("repository") && (
    <Card title="Version control">
      <ProjectConnections
        {...api}
        workspaceId={workspaceId}
        data={data}
        workspace={workspace}
        act={act}
        saveSettings={saveSettings}
        reportError={reportError}
        repository={repository}
        reopened={reopened}
        onRepositoryStale={() => setRepositoryReload((n) => n + 1)}
      />
      {repositoryStatus}
      {section === "repository" && !repository && (
        <p className={muted}>
          No version control status available. Attach a Git project folder to
          see its local and remote state.
        </p>
      )}
    </Card>
  );
  const folder = (show("folder") || show("exclusions")) && (
    <Card
      title={
        section === "exclusions"
          ? "Folder exclusions"
          : section === "folder"
            ? "Folder"
            : "Folder and exclusions"
      }
      action={
        <Button onClick={onAttachFolder}>
          {workspace?.root ? "Change folder" : "Attach folder"}
        </Button>
      }
    >
      <div hidden={section === "exclusions"}>
        {workspace?.root ? (
          <p className="break-all font-mono text-ui-meta">
            {displayPath(workspace.root)}
          </p>
        ) : (
          <p className={muted}>
            This project was saved without a folder. Attach its research folder
            to browse files and continue working. Your saved documents, notes,
            and conversations stay here.
          </p>
        )}
        {workspace?.missingRootAt && (
          <Notice tone="warning">
            This folder could not be found. It may have been moved or is on a
            disk that is not connected.
          </Notice>
        )}
      </div>
      {workspace?.root && (
        <>
          <div hidden={section === "exclusions"}>
            <div className="flex flex-wrap items-center gap-3">
              <Button onClick={() => void act({ action: "refresh" })}>
                Refresh file list
              </Button>
              {section !== "files" && (
                <Checkbox
                  label="Check for changes every 30 seconds"
                  checked={watch}
                  onChange={(checked) => setWatch(checked)}
                />
              )}
            </div>
            <p className={muted}>{data.workingCopyStatus}</p>
            {inventory && (
              <p className={muted}>
                {plural(inventory.files.length, "file")} listed, last refreshed{" "}
                {dateTimeLabel(inventory.capturedAt)}.
                {!inventory.complete &&
                  " Some files could not be read or were skipped."}
              </p>
            )}
            {(unreadable.length > 0 || Boolean(inventory?.warnings.length)) && (
              <Notice variant="inline" tone="warning">
                {unreadable.slice(0, 10).map((f) => (
                  <p key={f.path}>
                    {f.path}: {fileStatusLabels[f.status] ?? f.status}
                  </p>
                ))}
                {inventory?.warnings.map((w) => (
                  <p key={w}>{w}</p>
                ))}
              </Notice>
            )}
            {!data.fileAcceptance && (
              <Notice>
                On this platform assistant edits stay in the edit’s copy and
                cannot be copied back into this folder.
              </Notice>
            )}
          </div>
          {section !== "exclusions" && (
            <AgentFileLocks workspaceId={workspaceId} />
          )}
          <Fold
            title="Folders and files to leave out"
            hidden={section === "folder"}
            open={section === "exclusions"}
          >
            <TextField
              multiline
              hideLabel
              label="Paths to leave out"
              value={ignoreDraft}
              onChange={(e) => setIgnoreDraft(e.target.value)}
              rows={3}
              placeholder="One path per line, relative to the folder"
              help="Build, cache, and version-control folders, and Git worktrees nested in this folder, are always left out."
            />
            <div>
              <Button
                disabled={!ignoredChanged || exclusions.feedback.pending}
                onClick={() => exclusions.save({ ignoredPaths: ignored })}
              >
                Save
              </Button>
              <SaveFeedback
                {...exclusions.feedback}
                dirty={ignoredChanged}
                retry={() => exclusions.save({ ignoredPaths: ignored })}
              />
            </div>
          </Fold>
        </>
      )}
    </Card>
  );
  const records = show("records") && (
    <>
      <ProjectSnapshots workspaceId={workspaceId} data={data} />
      <ProjectChecks workspaceId={workspaceId} active={active} />
      <EarlierRecords
        workspaceId={workspaceId}
        root={workspace?.root ?? null}
        reportError={reportError}
        onChanged={onChanged}
      />
    </>
  );
  // One page, in a fixed order: assistants, documents, the folder, version
  // control, snapshots, the citation check, then earlier records. Commands and
  // sharing are the page's other tabs.
  return (
    <div className="project-settings" data-section={section}>
      {show("assistants") && (
        <ProjectAssistantAccess
          workspaceId={workspaceId}
          reportError={reportError}
          // Settings saved before Kind was retired may still hold it.
          retiredGrant={
            (data.settings.body as { kind?: unknown }).kind === "grant"
          }
        />
      )}
      {documents}
      {!section && folders.length > 0 && workspace?.root && (
        <ProjectFolders
          folders={folders}
          onShowFolder={onShowFolder}
          folderSettings={(scoped, changed, locate) => (
            <ProjectSettings
              {...scoped}
              section="files"
              watch={false}
              setWatch={() => {}}
              onImportPaper={() => {}}
              onAttachFolder={locate}
              onChanged={changed}
            />
          )}
          api={{
            ...api,
            data,
            workspace,
            act,
            saveSettings,
            workspaceId,
            reportError,
          }}
        />
      )}
      {folder}
      {versionControl}
      {records}
    </div>
  );
}
