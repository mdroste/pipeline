// A manuscript jump uses the same save-before-switch guard as the file menu.
// Keep positions private to this document and edit copy.
import { useState } from "react";
import { studioClient } from "../../lib/studioClient";
import { projectFileScope } from "../../lib/sharedFileDrafts";
import {
  manuscriptPath,
  manuscriptRoot,
  suggestedRoot,
  type ReferencePosition,
} from "../../lib/manuscriptReferences";
import type { ReferenceNavigation } from "../file-workspace/useReferenceNavigation";
import type { SourceLineRequest } from "../file-workspace/SourceEditor";
import type { useStudioAction } from "./useStudioAction";

interface Options {
  workspaceId: string;
  documentId?: string | null;
  checkpoint: string;
  selected?: string | null;
  path: string;
  paths: string[];
  dirty: boolean;
  run: ReturnType<typeof useStudioAction>["run"];
  stashDraft: () => void;
  openFile: (target: string, checkpoint: string) => Promise<void>;
  reveal: (target: SourceLineRequest) => void;
}

export function useManuscriptReferences({
  workspaceId,
  documentId,
  checkpoint,
  selected,
  path,
  paths,
  dirty,
  run,
  stashDraft,
  openFile,
  reveal,
}: Options): ReferenceNavigation | undefined {
  const scope = projectFileScope(workspaceId, checkpoint);
  const key = JSON.stringify([scope, documentId, selected]);
  const [navigation, setNavigation] = useState({
    key,
    root: "",
    history: [] as ReferencePosition[],
  });
  const { root, history } =
    navigation.key === key ? navigation : { root: "", history: [] };
  if (!manuscriptPath.test(path)) return;
  const source =
    root ||
    (selected && manuscriptRoot.test(selected)
      ? selected
      : suggestedRoot(path, paths));
  const go = (target: ReferencePosition, next: ReferencePosition[]) => {
    void run(async () => {
      if (target.path !== path) {
        stashDraft();
        await openFile(target.path, checkpoint);
      }
      setNavigation({ key, root: source, history: next });
      reveal({ ...target, focusEditor: true });
    });
  };
  return {
    scope,
    path,
    paths,
    draft: dirty,
    root: source,
    setRoot: (root) => setNavigation({ key, root, history }),
    read: async (target) => ({
      text: (await studioClient.editor(workspaceId, target, checkpoint || null))
        .content,
    }),
    jump: (target, origin) => go(target, [...history.slice(-99), origin]),
    showBack: true,
    back: history.length
      ? () => go(history[history.length - 1], history.slice(0, -1))
      : undefined,
  };
}
