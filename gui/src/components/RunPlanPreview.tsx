import { useSetupReads } from "./reviewSetupReads";
import { useEffect, useState } from "react";
import type { PipelineConfig } from "../lib/workflowTypes";
import {
  adaptiveAgentCount,
  adaptiveAgentRange,
  isAutoReview,
} from "../lib/autoReview";
import { makesOverview } from "../lib/callsModel";
import type { WaveSelection } from "../lib/workflowOverview";
import WaveDiagram from "./WaveDiagram";
import StepDetails from "./review-setup/StepDetails";
import Spinner from "../ui/Spinner";
import Notice from "../ui/Notice";
import { workbenchErrorMessage } from "../lib/workbenchError";

/** Live preview of the active workflow on the New review screen: what
 * will actually run. Selecting a stage shows its details below the diagram;
 * only "Edit in designer" leaves setup. */
export default function RunPlanPreview({
  refreshKey,
  onOpenDesigner,
}: {
  refreshKey: number;
  inputMode: string;
  hasInput: boolean;
  /** Opens a stage in the designer; omitted while setup is busy. */
  onOpenDesigner?: (stageId?: string) => void;
}) {
  const [selected, setSelected] = useState<WaveSelection | null>(null);
  const [config, setConfig] = useState<PipelineConfig | null>(null);
  const [profileName, setProfileName] = useState("");
  const [error, setError] = useState<string | null>(null);
  const reads = useSetupReads(refreshKey);
  useEffect(() => {
    let stale = false;
    reads
      .workflow()
      .then(([loaded, profiles, active]) => {
        if (stale) return;
        setConfig(loaded);
        setProfileName(
          profiles.find((profile) => profile.id === active)?.name ?? "",
        );
        setError(null);
      })
      .catch((caught) => {
        if (!stale) setError(workbenchErrorMessage(caught));
      });
    return () => {
      stale = true;
    };
  }, [reads]);
  if (error)
    return (
      <Notice tone="error" role="alert">
        Couldn't load the review plan. {error}
      </Notice>
    );
  if (!config)
    return (
      <div className="min-h-full">
        <Spinner label="Loading review plan…" />
      </div>
    );
  return (
    <div className="pt-4">
      <div className="w-full max-w-2xl">
        <div className="mb-6 text-center">
          {profileName && (
            <h2 className="text-ui-title font-semibold text-ink">
              {profileName}
            </h2>
          )}
        </div>
        <WaveDiagram
          steps={config.steps}
          merge={config.merge}
          inputMode={config.extraction?.input_mode}
          adaptiveReview={isAutoReview(config)}
          adaptiveAgentCount={adaptiveAgentCount(config)}
          adaptiveAgentRange={adaptiveAgentRange(config)}
          overview={makesOverview(config)}
          hideBookkeeping
          selectedId={selected}
          onSelect={(id) =>
            setSelected((current) => (current === id ? null : id))
          }
          hint="Select a stage to see what it reads, which model runs it and what it produces."
        />
        {selected && (
          <div className="mt-4 border-t border-line pt-3">
            <StepDetails
              selection={selected}
              config={config}
              onEdit={onOpenDesigner}
            />
          </div>
        )}
      </div>
    </div>
  );
}
