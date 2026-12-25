import type { ProjectHome } from "../../lib/projectClient";
import type { Workspace } from "../../lib/workbench/sessionTypes";
import type { OverviewAction } from "../../lib/project-overview/types";
import { workingSourceResolver } from "../../lib/project-overview/documents";
import { workspaceFileAdapter } from "../../lib/fileWorkspaceClient";
import { useProjectEnvironment } from "../../lib/projectEnvironment";
import type { PaperWithRevision } from "../../lib/workbench/researchTypes";
import type { DocumentMenuActions } from "./DocumentMenuItems";

/** The actions in a document's menu: read, edit and compare it, copy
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
