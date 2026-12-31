import { useEffect, useState } from "react";
import type { PipelineConfig } from "../../lib/workflowTypes";
import { useSetupReads } from "../reviewSetupReads";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import Skeleton from "../../ui/Skeleton";
import ReviewStepList from "./ReviewStepList";
import { workbenchErrorMessage } from "../../lib/workbenchError";

/** The chosen workflow's steps, for Review details before the review is
 *  prepared. */
export default function ReviewWorkflowSteps({
  refreshKey,
  disabled,
  onConfigure,
}: {
  refreshKey: number;
  disabled: boolean;
  onConfigure: (stageId?: string) => void;
}) {
  const reads = useSetupReads(refreshKey);
  const [config, setConfig] = useState<PipelineConfig | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let live = true;
    setConfig(null);
    setError(null);
    reads
      .config()
      .then((value) => {
        if (live) setConfig(value);
      })
      .catch((cause) => {
        if (live) setError(workbenchErrorMessage(cause));
      });
    return () => {
      live = false;
    };
  }, [reads, attempt]);
  if (error)
    return (
      <Notice
        tone="error"
        role="alert"
        action={
          <Button size="sm" onClick={() => setAttempt((n) => n + 1)}>
            Retry
          </Button>
        }
      >
        Couldn’t load the review steps. {error}
      </Notice>
    );
  if (!config) return <Skeleton label="Loading review steps…" lines={3} />;
  return (
    <ReviewStepList
      config={config}
      onConfigure={disabled ? undefined : onConfigure}
    />
  );
}
