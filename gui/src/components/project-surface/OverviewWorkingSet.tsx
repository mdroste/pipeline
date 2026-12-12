import type { ProjectHome } from "../../lib/projectClient";
import type { Workspace } from "../../lib/workbench/sessionTypes";
import type { OverviewAction } from "../../lib/project-overview/types";
import { documentSourcePath } from "../../lib/project-overview/documentSource";
import { documentTypeLabel } from "../../lib/documentTypes";
import { projectDate } from "../../lib/projectIndex";
import { currentManuscript } from "../../lib/project-overview/manuscript";
import { workspaceFileAdapter } from "../../lib/fileWorkspaceClient";
import { useProjectEnvironment } from "../../lib/projectEnvironment";
import type { PaperWithRevision } from "../../lib/workbench/researchTypes";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import DocumentMenuItems from "./DocumentMenuItems";

export default function OverviewWorkingSet({
  data,
  workspace,
  onAction,
  onError,
  limit = 4,
  recentRevisions = [],
}: {
  limit?: number;
  recentRevisions?: string[];
  data: ProjectHome;
  workspace: Workspace | null;
  onAction: (action: OverviewAction) => void;
  /** Reports a failed Show in folder or Open externally. */
  onError?: (cause: unknown) => void;
}) {
  const { embeddedDialogs } = useProjectEnvironment();
  const menu = useContextMenu<PaperWithRevision>();
  const sourceOf = (document: PaperWithRevision) =>
    data.settings.body.outputSources?.[document.paper.id] ??
    documentSourcePath(
      document,
      workspace?.root,
      data.inventory?.body.files.map((file) => file.path) ?? [],
    );
  // The buttons on each card, plus copying and the source file's folder.
  const actions = (document: PaperWithRevision) => {
    const revisionId = document.revision!.id;
    const source = sourceOf(document);
    // A sample project has no folder on this computer.
    const files =
      source && workspace && !embeddedDialogs
        ? workspaceFileAdapter({ workspaceId: workspace.id })
        : null;
    const attempt = (work: Promise<void> | undefined) =>
      void work?.catch((cause: unknown) => onError?.(cause));
    return {
      read: () => onAction({ kind: "document", label: "Read", revisionId }),
      edit: source
        ? () =>
            onAction({
              kind: "document",
              label: "Edit",
              revisionId,
              mode: "edit",
            })
        : undefined,
      compare: () =>
        onAction({
          kind: "document",
          label: "Compare",
          revisionId,
          mode: "compare",
        }),
      title: document.paper.title,
      sourcePath: source,
      reveal:
        files?.reveal && source
          ? () => attempt(files.reveal?.(source))
          : undefined,
      external:
        files?.external && source
          ? () => attempt(files.external?.(source))
          : undefined,
    };
  };
  const primaryId = currentManuscript(data).paper?.paper.id;
  const documents = data.papers
    .filter((item) => item.revision && !item.paper.archived)
    .sort(
      (a, b) =>
        Number(b.paper.id === primaryId) - Number(a.paper.id === primaryId) ||
        Number(Boolean(b.paper.pinned)) - Number(Boolean(a.paper.pinned)) ||
        b.paper.updatedAt.localeCompare(a.paper.updatedAt),
    );
  return (
    <div className="overview-working-set">
      {documents
        .filter((doc) => !recentRevisions.includes(doc.revision!.id))
        .slice(0, limit)
        .map((document) => {
          const revision = document.revision!;
          const source = sourceOf(document);
          return (
            <article
              className="overview-artifact"
              key={document.paper.id}
              onContextMenu={menu.onContextMenu(document)}
            >
              <div>
                <h3 title={document.paper.title}>{document.paper.title}</h3>
                <p className="overview-meta">
                  {documentTypeLabel(document.paper)} · Saved{" "}
                  {projectDate(revision.capturedAt)}
                </p>
              </div>
              <div className="overview-actions">
                {source && (
                  <button
                    type="button"
                    className="ui-button ui-button--link ui-button--sm"
                    aria-label={`Edit ${document.paper.title}`}
                    onClick={() =>
                      onAction({
                        kind: "document",
                        label: "Edit",
                        revisionId: revision.id,
                        mode: "edit",
                      })
                    }
                  >
                    Edit
                  </button>
                )}
                <button
                  type="button"
                  className="ui-button ui-button--link ui-button--sm"
                  aria-label={`Read ${document.paper.title}`}
                  onClick={() =>
                    onAction({
                      kind: "document",
                      label: "Read",
                      revisionId: revision.id,
                    })
                  }
                >
                  Read
                </button>
                <button
                  type="button"
                  className="ui-button ui-button--link ui-button--sm"
                  aria-label={`Compare ${document.paper.title}`}
                  onClick={() =>
                    onAction({
                      kind: "document",
                      label: "Compare",
                      revisionId: revision.id,
                      mode: "compare",
                    })
                  }
                >
                  Compare
                </button>
              </div>
            </article>
          );
        })}
      {!documents.length && limit === 4 && (
        <p className="overview-meta">
          Open your research folder or add a document to begin.
        </p>
      )}
      <ContextMenu
        menu={menu}
        label={`Actions for ${menu.target?.paper.title ?? "document"}`}
      >
        {menu.target && <DocumentMenuItems actions={actions(menu.target)} />}
      </ContextMenu>
    </div>
  );
}
