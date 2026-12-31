import { workflowDescription } from "../lib/workflowDescriptions";
import { useSetupReads } from "./reviewSetupReads";
import { useState, useEffect, useRef } from "react";
import Select from "../ui/Select";
import Button from "../ui/Button";
import Notice from "../ui/Notice";
import SettingRow from "../ui/SettingRow";
import Skeleton from "../ui/Skeleton";
import Spinner from "../ui/Spinner";
import IconButton from "../ui/IconButton";
import { Icon } from "../ui/icons";
import { Menu, MenuItem } from "../ui/Menu";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { useReviewSetupEnvironment } from "./reviewSetupEnvironment";
import type { PipelineConfig, ProfileSummary } from "../lib/workflowTypes";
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
      console.error("Couldn’t switch the workflow:", e);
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
        Couldn’t load the workflow{error ? `. ${error}` : "."}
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
    <div>
      <div>
        <SettingRow
          label="Workflow"
          description={active && workflowDescription(active).outcome}
        >
          <div className="review-row-control">
            <Select
              label="Workflow"
              value={activeId}
              options={options}
              onChange={(id) => void handleSwitch(id)}
              disabled={disabled || switching}
              className="min-w-0 flex-1"
            />
            <IconButton
              ref={actionsRef}
              label="Workflow actions"
              aria-haspopup="menu"
              aria-expanded={actionsOpen}
              disabled={disabled || switching}
              onClick={() => setActionsOpen(!actionsOpen)}
            >
              <Icon name="more" />
            </IconButton>
          </div>
        </SettingRow>
      </div>
      <Menu
        open={actionsOpen && !disabled && !switching}
        onClose={() => setActionsOpen(false)}
        anchorRef={actionsRef}
        label="Workflow actions"
        align="end"
      >
        <MenuItem onSelect={() => setComparing(true)}>
          Compare workflows…
        </MenuItem>
        <MenuItem onSelect={onConfigure}>
          {active?.builtin ? "Duplicate to edit…" : "Edit workflow"}
        </MenuItem>
      </Menu>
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
      {active?.invalid && (
        <Notice variant="inline" tone="warning" role="alert">
          {active.invalid}
        </Notice>
      )}
      {/* While the comparison is open it reports the switch itself. */}
      {switchError && !comparing && (
        <Notice variant="inline" tone="error" role="alert">
          Couldn’t switch the workflow. {switchError}
        </Notice>
      )}
      {switching && !comparing && (
        <Spinner inline label="Switching workflow…" />
      )}
    </div>
  );
}
