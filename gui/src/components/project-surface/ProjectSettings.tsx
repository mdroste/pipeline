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
import ProjectConnections from "./ProjectConnections";
import ProjectSnapshots from "./ProjectSnapshots";
import ProjectChecks from "./ProjectChecks";
import ProjectAssistantAccess from "./ProjectAssistantAccess";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import {
  Card,
  button,
  input,
  muted,
  notice,
  earlierVersionLabel,
  versionLabel,
  formatDate,
  type SurfaceApi,
} from "./shared";

// Why the inventory holds no hash for a file; an unknown status shows as is.
const fileStatusLabels: Record<string, string> = {
  unavailable: "could not be read",
  unsupported: "not a regular file",
  unhashed_large_file: "larger than 32 MB, not read",
  unhashed_capture_limit: "not read, the 256 MB limit for one pass was reached",
};

export type ProjectSettingsSection =
  | "assistants"
  | "documents"
  | "folder"
  | "exclusions"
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
  ...api
}: SurfaceApi & {
  /** False while this retained view is hidden; showing it again reloads Git. */
  active?: boolean;
  watch: boolean;
  setWatch: (value: boolean) => void;
  onImportPaper: (folder: boolean) => void;
  onAttachFolder: () => void;
  /** The overview embeds one bounded section; the full route retains all. */
  section?: ProjectSettingsSection;
  /** Reloads project data after a write other views show, such as new notes. */
  onChanged?: () => void;
}) {
  const show = (name: ProjectSettingsSection) => !section || section === name;
  const [ignoreDraft, setIgnoreDraft] = useState(() =>
    data.settings.body.ignoredPaths.join("\n"),
  );
  const previousSettings = useRef(data.settings.body);
  useEffect(() => {
    // Options and the full settings route may both be retained. Refresh the
    // draft while it still matches the last saved value, without replacing
    // local edits.
    const previous = previousSettings.current;
    const current = data.settings.body;
    setIgnoreDraft((draft) =>
      draft
        .split(/\r?\n/)
        .map((line) => line.trim())
        .filter(Boolean)
        .join("\n") === previous.ignoredPaths.join("\n")
        ? current.ignoredPaths.join("\n")
        : draft,
    );
    previousSettings.current = current;
  }, [data.settings.body]);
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
  const inventory = data.inventory?.body;
  const unreadable = inventory?.files.filter((f) => !f.hash) ?? [];
  return (
    <div
      className={section ? "overview-settings" : "mx-auto max-w-6xl space-y-5"}
      data-section={section}
    >
      {!section && <h2 className="text-lg font-semibold">Project settings</h2>}
      <div className="workspace-overview-details-body">
        {show("documents") && (
          <div className="mb-4 flex flex-wrap gap-2">
            <button className={button} onClick={() => onImportPaper(false)}>
              Add document
            </button>
            <button className={button} onClick={() => onImportPaper(true)}>
              Import LaTeX folder
            </button>
          </div>
        )}
        <div className="grid gap-5 lg:grid-cols-2">
          {show("repository") && (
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
          )}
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
          {show("documents") && (
            <Card title="Main paper">
              {!versions.length && (
                <p className={muted}>No paper selected. A paper is optional.</p>
              )}
              <label className="block text-ui-label">
                Primary manuscript
                <select
                  aria-label="Primary manuscript"
                  className={`${input} mt-1`}
                  value={
                    currentManuscript(data).chosen
                      ? currentManuscript(data).paper?.paper.id
                      : ""
                  }
                  onChange={(e) =>
                    void saveSettings({
                      primaryDocumentId: e.target.value || null,
                    })
                  }
                >
                  <option value="">Not chosen</option>
                  {versions.map((p) => (
                    <option key={p.paper.id} value={p.paper.id}>
                      {p.paper.title}
                    </option>
                  ))}
                </select>
              </label>
              <label className="block text-ui-label">
                Reference version
                <select
                  aria-label="Reference version of the paper"
                  className={`${input} mt-1`}
                  value={data.settings.body.manuscriptRevisionId ?? ""}
                  onChange={(e) =>
                    void saveSettings({
                      manuscriptRevisionId: e.target.value || null,
                    })
                  }
                >
                  <option value="">Not chosen</option>
                  {versions.map((p) => (
                    <option key={p.revision!.id} value={p.revision!.id}>
                      {versionLabel(p)}
                    </option>
                  ))}
                  {earlier.map((id) => (
                    <option key={id} value={id}>
                      {earlierVersionLabel(id)}
                    </option>
                  ))}
                </select>
              </label>
              <p className={muted}>
                The manuscript uses its latest saved version. The reference
                stays on the version you select.
              </p>
            </Card>
          )}

          {show("repository") && repository && (
            <Card
              title="Repository"
              action={
                repository.remote && (
                  <button
                    className={button}
                    disabled={checking}
                    title="Fetches updates without merging or publishing changes"
                    onClick={() => void checkRemote()}
                  >
                    {checking
                      ? "Checking…"
                      : `Check ${remoteLabel(repository.remote)} now`}
                  </button>
                )
              }
            >
              <p className="text-sm">
                {repository.remote
                  ? remoteSummary(repository.remote)
                  : "Local Git repository with no remote"}
                {repository.branch ? ` · branch ${repository.branch}` : ""}
              </p>
              <p className={muted}>
                {repository.upstream
                  ? repository.fetchedAt
                    ? `${repository.ahead} to push, ${repository.behind} to pull, as of ${formatDate(repository.fetchedAt)}.`
                    : `${repository.ahead} to push and ${repository.behind} to pull. Not checked against the remote yet.`
                  : "This branch does not track a remote branch."}{" "}
                {repository.changed + repository.untracked > 0 &&
                  `${repository.changed} uncommitted and ${repository.untracked} untracked files.`}
              </p>
              <p className={muted}>
                Check fetches updates from the remote using your Git
                credentials.
              </p>
            </Card>
          )}

          {section === "repository" && !repository && (
            <p className={muted}>
              No repository status available. Attach a Git project folder to see
              its local and remote state.
            </p>
          )}
          {(show("folder") || show("exclusions")) && (
            <Card
              title={section === "exclusions" ? "Folder exclusions" : "Folder"}
              action={
                <button className={button} onClick={onAttachFolder}>
                  {workspace?.root ? "Change folder" : "Attach folder"}
                </button>
              }
            >
              <div hidden={section === "exclusions"}>
                {workspace?.root ? (
                  <p className="break-all font-mono text-xs">
                    {displayPath(workspace.root)}
                  </p>
                ) : (
                  <p className={muted}>
                    This project was saved without a folder. Attach its research
                    folder to browse files and continue working. Your saved
                    documents, notes, and conversations stay here.
                  </p>
                )}
                {workspace?.missingRootAt && (
                  <p className={notice}>
                    This folder could not be found. It may have been moved or is
                    on a disk that is not connected.
                  </p>
                )}
              </div>
              {workspace?.root && (
                <>
                  <div hidden={section === "exclusions"}>
                    <div className="flex flex-wrap items-center gap-3">
                      <button
                        className={button}
                        onClick={() => void act({ action: "refresh" })}
                      >
                        Refresh file list
                      </button>
                      <label className={`flex items-center gap-1.5 ${muted}`}>
                        <input
                          type="checkbox"
                          checked={watch}
                          onChange={(e) => setWatch(e.target.checked)}
                        />
                        Check for changes every 30 seconds
                      </label>
                    </div>
                    <p className={muted}>{data.workingCopyStatus}</p>
                    {inventory && (
                      <p className={muted}>
                        {inventory.files.length} files listed, last refreshed{" "}
                        {formatDate(inventory.capturedAt)}.
                        {!inventory.complete &&
                          " Some files could not be read or were skipped."}
                      </p>
                    )}
                    {unreadable.slice(0, 10).map((f) => (
                      <p key={f.path} className="text-xs text-warning">
                        {f.path}: {fileStatusLabels[f.status] ?? f.status}
                      </p>
                    ))}
                    {inventory?.warnings.map((w) => (
                      <p key={w} className="text-xs text-warning">
                        {w}
                      </p>
                    ))}
                    {!data.fileAcceptance && (
                      <p className={notice}>
                        On this platform the assistant can edit a working copy,
                        but its edits cannot be copied back into this folder.
                      </p>
                    )}
                  </div>
                  {section !== "exclusions" && (
                    <AgentFileLocks workspaceId={workspaceId} />
                  )}
                  <details
                    hidden={section === "folder"}
                    open={section === "exclusions" || undefined}
                  >
                    <summary className={`cursor-pointer ${muted}`}>
                      Folders and files to leave out
                    </summary>
                    <textarea
                      aria-label="Paths to leave out"
                      className={`${input} mt-2`}
                      value={ignoreDraft}
                      onChange={(e) => setIgnoreDraft(e.target.value)}
                      rows={3}
                      placeholder="One path per line, relative to the folder"
                    />
                    <p className={`my-2 ${muted}`}>
                      Build, cache, and version-control folders, and Git
                      worktrees nested in this folder, are always left out.
                    </p>
                    <button
                      className={button}
                      onClick={() =>
                        void saveSettings({
                          ignoredPaths: ignoreDraft
                            .split("\n")
                            .map((p) => p.trim())
                            .filter(Boolean),
                        })
                      }
                    >
                      Save
                    </button>
                  </details>
                </>
              )}
            </Card>
          )}

          {show("records") && <ProjectChecks workspaceId={workspaceId} />}
          {show("records") && (
            <ProjectSnapshots workspaceId={workspaceId} data={data} />
          )}
          {show("records") && (
            <EarlierRecords
              workspaceId={workspaceId}
              root={workspace?.root ?? null}
              reportError={reportError}
              onChanged={onChanged}
            />
          )}
        </div>
      </div>
    </div>
  );
}
