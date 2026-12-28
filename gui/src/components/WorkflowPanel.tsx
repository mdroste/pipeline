import { workflowDescription } from "../lib/workflowDescriptions";
import { useSetupReads } from "./reviewSetupReads";
import { useState, useEffect, useId, useRef } from "react";
import Select from "../ui/Select";
import Button from "../ui/Button";
import Notice from "../ui/Notice";
import Skeleton from "../ui/Skeleton";
import IconButton from "../ui/IconButton";
import { Icon } from "../ui/icons";
import { Menu, MenuItem } from "../ui/Menu";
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
  const [actionsOpen, setActionsOpen] = useState(false);
  const actionsRef = useRef<HTMLButtonElement>(null);
  const [config, setConfig] = useState<PipelineConfig | null>(null);
  const [profiles, setProfiles] = useState<ProfileSummary[]>([]);
  const [activeId, setActiveId] = useState<string>("");
  const [loading, setLoading] = useState(true);
  const [switching, setSwitching] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // A failed switch leaves the current workflow active, so it is reported under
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
    return <Skeleton label="Loading workflow…" lines={2} />;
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
        Couldn't load the workflow{error ? `. ${error}` : "."}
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
          ...own.map((p) => option(p, "Your workflows")),
        ]
      : profiles.map((p) => option(p));
  return (
    <div className="review-workflow-picker">
      <div className="review-design-row">
        <div className="review-design-copy">
          <label id={selectId}>Workflow</label>
          {active && <p>{workflowDescription(active).outcome}</p>}
        </div>
        <Select
          labelledBy={selectId}
          value={activeId}
          options={options}
          onChange={(id) => void handleSwitch(id)}
          disabled={disabled || switching}
          className="review-design-select"
        />
        <Button
          size="sm"
          variant="quiet"
          aria-label="Compare workflows"
          disabled={disabled || switching}
          onClick={() => setComparing(true)}
        >
          Compare
        </Button>
        <IconButton
          ref={actionsRef}
          label="Workflow actions"
          aria-haspopup="menu"
          aria-expanded={actionsOpen}
          disabled={disabled || switching}
          onClick={() => setActionsOpen(!actionsOpen)}
        >
          <Icon name="more" className="h-4 w-4" />
        </IconButton>
        <Menu
          open={actionsOpen && !disabled && !switching}
          onClose={() => setActionsOpen(false)}
          anchorRef={actionsRef}
          label="Workflow actions"
          align="end"
        >
          <MenuItem
            description={
              active?.builtin
                ? "Built-in workflows stay as shipped."
                : undefined
            }
            onSelect={onConfigure}
          >
            {active?.builtin ? "Duplicate to edit…" : "Edit workflow"}
          </MenuItem>
        </Menu>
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
          Couldn’t switch the workflow. {switchError}
          <ReportIssueLink />
        </p>
      )}
      {switching && !comparing && (
        <p role="status" className="mt-1 text-ui-meta text-ink-muted">
          Switching workflow…
        </p>
      )}
    </div>
  );
}
