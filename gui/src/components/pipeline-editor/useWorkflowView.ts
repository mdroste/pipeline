import { useCallback, useState } from "react";
import type { WorkflowLintWarning } from "../../lib/pipelineHelpers";

export function useWorkflowView() {
  const [addStepOpen, setAddStepOpen] = useState(false);
  const [warningTarget, setWarningTarget] = useState<
    (WorkflowLintWarning & { request: number }) | null
  >(null);
  // A warning target is a one-shot request: once the step editor has shown
  // the field, clear it so it does not replay on later visits.
  const clearWarningTarget = useCallback(
    (request: number) =>
      setWarningTarget((current) =>
        current?.request === request ? null : current,
      ),
    [],
  );
  const [navigatorView, setNavigatorView] = useState<"stage" | "schemas">(
    "stage",
  );
  const [editorMode, setEditorMode] = useState<"basic" | "advanced">("basic");
  const [catalogTab, setCatalogTab] = useState<"subjects" | "methods" | null>(
    null,
  );
  return {
    warningTarget,
    setWarningTarget,
    clearWarningTarget,
    addStepOpen,
    setAddStepOpen,
    navigatorView,
    setNavigatorView,
    editorMode,
    setEditorMode,
    catalogTab,
    setCatalogTab,
  };
}
export type WorkflowView = ReturnType<typeof useWorkflowView>;
