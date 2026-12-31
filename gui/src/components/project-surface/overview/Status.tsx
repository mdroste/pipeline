// Overview's two status lines. The top one says what the paper is and how it
// stands; the footer says, in plain words, whether the project's changes are
// saved to version history and whether the shared copy has news. Branch
// names, "ahead" and "behind" stay in Changes → Your changes.
import { plural } from "../../../lib/format";
import { dateTimeLabel, relativeTime } from "../../../lib/time";
import { documentTypeLabel } from "../../../lib/documentTypes";
import { remoteLabel } from "../../../lib/repositoryClient";
import type { RepositoryStatus } from "../../../lib/repositoryClient";
import { displayPath } from "../../../lib/displayPath";
import Button from "../../../ui/Button";
import WorkspaceMenu from "../../WorkspaceMenu";
import DocumentMenuItems from "../DocumentMenuItems";
import { useDocumentCommands } from "../useDocumentCommands";
import { OverviewStatus } from "../map/OverviewPaper";
import type { LayoutProps } from "./useOverviewData";

/** The paper's file, its last build and length and what needs a look; or the
 * main document and when it was saved. */
export function OverviewStatusLine({ model, project, act }: LayoutProps) {
  const commands = useDocumentCommands({
    data: project.data,
    workspace: project.workspace,
    onAction: act,
    onError: project.reportError,
    sourceOf: model.sourceOf,
  });
  const map = model.reading.map;
  const primary = model.primary;
  const menu = primary && (
    <WorkspaceMenu label={`Actions for ${primary.paper.title}`}>
      <DocumentMenuItems actions={commands(primary)} />
    </WorkspaceMenu>
  );
  if (map?.paper)
    return (
      // The tour points at the paper's line by this class.
      <div className="overview-paper ov-status">
        <OverviewStatus map={map} onAction={act} />
        {menu}
      </div>
    );
  if (primary)
    return (
      <div className="overview-paper ov-status">
        <p className="map-status">
          <button
            type="button"
            className="map-path map-path--title"
            aria-label={`Read ${primary.paper.title}`}
            onClick={commands(primary).read}
          >
            {primary.paper.title}
          </button>
          <span>
            {" "}
            · {documentTypeLabel(primary.paper)} ·{" "}
            <time
              dateTime={primary.revision!.capturedAt}
              title={dateTimeLabel(primary.revision!.capturedAt)}
            >
              saved {relativeTime(primary.revision!.capturedAt)}
            </time>
          </span>
        </p>
        {menu}
      </div>
    );
  const root = project.workspace?.root;
  return (
    <p className="overview-meta ov-status">
      {root ? displayPath(root) : "No folder attached"}
    </p>
  );
}

/** "All changes saved to version history" or "3 changes not yet saved",
 * then what the shared copy holds. Undefined when the folder is not a
 * repository. */
export function versionControlText(
  repository: RepositoryStatus,
  stale: boolean,
): string {
  const host = remoteLabel(repository.remote);
  const changes = repository.changed + repository.untracked;
  const parts = [
    repository.conflicts
      ? `${plural(repository.conflicts, "file has", "files have")} conflicting changes`
      : null,
    changes
      ? `${plural(changes, "change")} not yet saved`
      : "All changes saved to version history",
  ];
  if (repository.remote && repository.upstream)
    parts.push(
      !repository.fetchedAt
        ? "Updates not checked"
        : repository.behind
          ? `${plural(repository.behind, "new commit")} on ${host}`
          : repository.ahead
            ? "Sync needed"
            : `Up to date with ${host}`,
    );
  if (stale) parts.push("may be out of date");
  return parts.filter(Boolean).join(" · ");
}

export function VersionControlSummary({
  model,
  project,
  checking,
  onCheck,
}: LayoutProps & { checking: boolean; onCheck: () => void }) {
  const repository = model.signals.repository;
  if (!repository) return <span />;
  const text = versionControlText(
    repository,
    model.signals.sources?.repository?.state === "error",
  );
  return (
    <div className="ov-version">
      <Button
        size="sm"
        variant="quiet"
        className="min-w-0"
        aria-label={`Version control: ${text}`}
        onClick={() => project.setTab("version-control")}
      >
        <span className="truncate">{text}</span>
      </Button>
      {repository.remote && repository.upstream && (
        <Button size="sm" variant="quiet" disabled={checking} onClick={onCheck}>
          {checking
            ? "Checking…"
            : `Check ${remoteLabel(repository.remote)} for updates`}
        </Button>
      )}
    </div>
  );
}
