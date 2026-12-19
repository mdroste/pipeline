import { workflowDescription } from "../lib/workflowDescriptions";
import { useSetupReads } from "./reviewSetupReads";
import { useState, useEffect, useId } from "react";
import Select from "../ui/Select";
import Button from "../ui/Button";
import Notice from "../ui/Notice";
import Skeleton from "../ui/Skeleton";
import Tooltip from "../ui/Tooltip";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { useReviewSetupEnvironment } from "./reviewSetupEnvironment";
import type { PipelineConfig, ProfileSummary } from "../lib/workflowTypes";
import ReportIssueLink from "./ReportIssueLink";
import ReviewWorkflowComparison from "./review-setup/ReviewWorkflowComparison";

interface Props {
  disabled: boolean;
  onConfigure: () => void;
  onProfileChange: (config?: PipelineConfig) => void;
  refreshKey: number;
}

export default function WorkflowPanel({
  disabled,
  onConfigure,
  onProfileChange,
  refreshKey,
}: Props) {
  const selectId = useId();
  const [comparing, setComparing] = useState(false);
  const [config, setConfig] = useState<PipelineConfig | null>(null);
  const [profiles, setProfiles] = useState<ProfileSummary[]>([]);
  const [activeId, setActiveId] = useState<string>("");
  const [loading, setLoading] = useState(true);
  const [switching, setSwitching] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // A failed switch leaves the current design active, so it is reported under
  // the picker instead of replacing it the way a failed load does.
  const [switchError, setSwitchError] = useState<string | null>(null);
  const [loadAttempt, setLoadAttempt] = useState(0);

  const reads = useSetupReads(refreshKey);
  const environment = useReviewSetupEnvironment();
  useEffect(() => {
    let stale = false;
    setLoading(true);
    setError(null);
    setSwitchError(null);
    reads
      .workflow()
      .then(([c, p, active]) => {
        if (stale) return;
        setConfig(c);
        setProfiles(p);
        setActiveId(active);
        setLoading(false);
      })
      .catch((caught) => {
        if (stale) return;
        console.error(caught);
        setError(workbenchErrorMessage(caught));
        setLoading(false);
      });
    return () => {
      stale = true;
    };
  }, [reads, loadAttempt]);

  const handleSwitch = async (id: string) => {
    setSwitching(true);
    setSwitchError(null);
    try {
      const newConfig = await environment.switchWorkflow({ id });
      setConfig(newConfig);
      setActiveId(id);
      onProfileChange(newConfig);
      setComparing(false);
    } catch (e) {
      console.error("Unable to switch profile:", e);
      setSwitchError(workbenchErrorMessage(e));
    } finally {
      setSwitching(false);
    }
  };

  if (loading) {
    return <Skeleton label="Loading review design…" lines={2} />;
  }
  if (error || !config) {
    return (
      <Notice
        tone="error"
        role="alert"
        action={
          <Button
            size="sm"
            onClick={() => setLoadAttempt((attempt) => attempt + 1)}
          >
            Retry
          </Button>
        }
      >
        Couldn't load the review design{error ? `. ${error}` : "."}
        <ReportIssueLink />
      </Notice>
    );
  }

  const active = profiles.find((p) => p.id === activeId);
  const builtins = profiles.filter((p) => p.builtin);
  const own = profiles.filter((p) => !p.builtin);
  const option = (p: ProfileSummary, group?: string) => ({
    value: p.id,
    label: p.invalid ? `${p.name} (needs repair)` : p.name,
    group,
  });
  const options =
    own.length > 0
      ? [
          ...builtins.map((p) => option(p, "Built-in")),
          ...own.map((p) => option(p, "Your designs")),
        ]
      : profiles.map((p) => option(p));
  const editButton = (
    <Button size="sm" variant="link" onClick={onConfigure} disabled={disabled}>
      {active?.builtin ? "Duplicate to edit" : "Edit design"}
    </Button>
  );
  return (
    <div className="review-workflow-picker">
      <label id={selectId}>Review design</label>
      <Select
        labelledBy={selectId}
        value={activeId}
        options={options}
        onChange={(id) => void handleSwitch(id)}
        disabled={disabled || switching}
        className="w-full"
      />
      {profiles.find((p) => p.id === activeId) && (
        <div className="mt-2.5 space-y-1.5 text-ui-meta leading-5 text-ink-muted">
          <p>
            {
              workflowDescription(profiles.find((p) => p.id === activeId)!)
                .outcome
            }
          </p>
        </div>
      )}
      <div className="review-workflow-actions">
        <Button
          size="sm"
          variant="quiet"
          aria-label="Compare review designs"
          disabled={disabled || switching}
          onClick={() => setComparing(true)}
        >
          Compare designs
        </Button>
        {active?.builtin ? (
          <Tooltip
            label={`${active.name} is built in and stays as shipped. Open it in the designer to make your own version.`}
          >
            {editButton}
          </Tooltip>
        ) : (
          editButton
        )}
      </div>
      {comparing && (
        <ReviewWorkflowComparison
          profiles={profiles}
          activeId={activeId}
          disabled={disabled}
          switching={switching}
          error={switchError}
          onSelect={(id) => void handleSwitch(id)}
          onClose={() => {
            setComparing(false);
            setSwitchError(null);
          }}
        />
      )}
      {profiles.find((p) => p.id === activeId)?.invalid && (
        <p role="alert" className="mt-1 text-ui-meta text-warning">
          {profiles.find((p) => p.id === activeId)?.invalid}
        </p>
      )}
      {/* While the comparison is open it reports the switch itself. */}
      {switchError && !comparing && (
        <p role="alert" className="mt-1 text-ui-meta text-danger">
          Couldn’t switch the review design. {switchError}
          <ReportIssueLink />
        </p>
      )}
      {switching && !comparing && (
        <p role="status" className="mt-1 text-ui-meta text-ink-muted">
          Switching review design…
        </p>
      )}
    </div>
  );
}
