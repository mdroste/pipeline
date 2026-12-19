import type { ProjectHome } from "../../lib/projectClient";
import type { Workspace } from "../../lib/workbench/sessionTypes";
import type { OverviewAction } from "../../lib/project-overview/types";
import { documentTypeLabel } from "../../lib/documentTypes";
import { dateTimeLabel } from "../../lib/time";
import {
  workingDocuments,
  workingSourceResolver,
} from "../../lib/project-overview/documents";
import type { ReactNode } from "react";
import { Icon } from "../../ui/icons";
import WorkspaceMenu from "../WorkspaceMenu";
import { workspaceFileAdapter } from "../../lib/fileWorkspaceClient";
import { useProjectEnvironment } from "../../lib/projectEnvironment";
import type { PaperWithRevision } from "../../lib/workbench/researchTypes";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import DocumentMenuItems, {
  type DocumentMenuActions,
} from "./DocumentMenuItems";

/** The actions on a document card or menu: read, edit and compare it, copy
 * its name or path, and show its source file. */
export function useDocumentCommands({
  data,
  workspace,
  onAction,
  onError,
  sourceOf = workingSourceResolver(data, workspace?.root),
}: {
  data: ProjectHome;
  workspace: Workspace | null;
  onAction: (action: OverviewAction) => void;
  onError?: (cause: unknown) => void;
  sourceOf?: ReturnType<typeof workingSourceResolver>;
}) {
  const { embeddedDialogs } = useProjectEnvironment();
  // The buttons on each card, plus copying and the source file's folder.
  return (document: PaperWithRevision): DocumentMenuActions => {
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
}

export default function OverviewWorkingSet({
  data,
  workspace,
  onAction,
  onError,
  sourceOf = workingSourceResolver(data, workspace?.root),
  items,
  status,
  shelf = false,
}: {
  items?: PaperWithRevision[];
  status?: ReactNode;
  shelf?: boolean;
  sourceOf?: ReturnType<typeof workingSourceResolver>;
  data: ProjectHome;
  workspace: Workspace | null;
  onAction: (action: OverviewAction) => void;
  /** Reports a failed Show in folder or Open externally. */
  onError?: (cause: unknown) => void;
}) {
  const menu = useContextMenu<PaperWithRevision>();
  const actions = useDocumentCommands({
    data,
    workspace,
    onAction,
    onError,
    sourceOf,
  });
  const documents = items ?? workingDocuments(data).slice(0, 4);
  return (
    <div className="overview-working-set">
      {documents.map((document) => {
        const revision = document.revision!;
        const commands = actions(document);
        if (shelf)
          return (
            <article
              key={document.paper.id}
              className="ov-tile"
              onContextMenu={menu.onContextMenu(document)}
            >
              <button
                type="button"
                onClick={commands.read}
                title={document.paper.title}
              >
                <span className="ov-art" data-kind="paper">
                  <Icon name="manuscript" />
                </span>
                <strong>{document.paper.title}</strong>
                <small>
                  {documentTypeLabel(document.paper)} ·{" "}
                  {dateTimeLabel(revision.capturedAt)}
                </small>
              </button>
              <WorkspaceMenu label={`Actions for ${document.paper.title}`}>
                <DocumentMenuItems actions={commands} />
              </WorkspaceMenu>
            </article>
          );
        return (
          <article
            className="overview-artifact"
            key={document.paper.id}
            onContextMenu={menu.onContextMenu(document)}
          >
            <Icon name="manuscript" className="ov-file" />
            <div className="ov-document-label">
              <h3 title={document.paper.title}>{document.paper.title}</h3>
              {status ?? (
                <p className="overview-meta">
                  {documentTypeLabel(document.paper)} · Saved{" "}
                  {dateTimeLabel(revision.capturedAt)}
                </p>
              )}
            </div>
            <div className="overview-actions">
              <button
                type="button"
                className="ui-button ui-button--sm"
                aria-label={`Read ${document.paper.title}`}
                onClick={commands.read}
              >
                <Icon name="book" />
                Read
              </button>
              {commands.edit && (
                <button
                  type="button"
                  className="ui-button ui-button--sm"
                  aria-label={`Edit ${document.paper.title}`}
                  onClick={commands.edit}
                >
                  Edit
                </button>
              )}
              <button
                type="button"
                className="ui-button ui-button--quiet ui-button--sm"
                aria-label={`Compare ${document.paper.title}`}
                onClick={commands.compare}
              >
                Compare
              </button>
            </div>
          </article>
        );
      })}
      {!documents.length && (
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
