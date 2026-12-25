import { useCallback, useId, useState } from "react";
import type { FileLocation } from "../../lib/fileLinks";
import type { ConversationSnapshot } from "../../lib/workbench/sessionTypes";

/** The files pane beside the open conversation, which closes when it changes. */
export default function useConversationArtifacts(
  sessionId: string | null,
  snapshot: ConversationSnapshot | null,
) {
  const id = useId();
  const scope =
    snapshot && snapshot.session.id === sessionId
      ? JSON.stringify([
          sessionId,
          snapshot.workspace?.id,
          (snapshot.folder ?? snapshot.workspace)?.root,
          snapshot.session.overrides?.projectCheckpointId,
        ])
      : null;
  const [selection, setSelection] = useState<{
    scope: string;
    location: FileLocation | null;
  } | null>(null);
  const isOpen = selection?.scope === scope;
  if (selection && !isOpen) setSelection(null);
  const collapse = useCallback(() => setSelection(null), []);
  const open = useCallback(
    (location: FileLocation | null) => {
      if (scope) setSelection({ scope, location });
    },
    [scope],
  );
  return {
    id,
    isOpen,
    /** The file to show first, where one was asked for. */
    location: isOpen ? selection.location : null,
    available: Boolean(scope),
    open,
    collapse,
  };
}
export type ConversationArtifactsPane = ReturnType<
  typeof useConversationArtifacts
>;
