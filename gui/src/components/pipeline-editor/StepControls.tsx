import { useRef, useState } from "react";
import Button from "../../ui/Button";
import { Menu, MenuGroups, MenuItem } from "../../ui/Menu";
import type { StepConfig } from "../../lib/workflowTypes";
import type { StepActions } from "./useStepActions";

/** The one action list for a review step: the step editor's Step actions
 * menu and a right-click on the step in the overview show these items. */
export function StepMenuItems({
  step,
  steps,
  actions,
  onOpen,
}: {
  step: StepConfig;
  steps: StepConfig[];
  actions: StepActions;
  /** Opens the step in the editor; absent where it is already open. */
  onOpen?: () => void;
}) {
  const sequential = steps.filter((item) => item.phase === "sequential");
  const position = sequential.findIndex((item) => item.id === step.id);
  return (
    <MenuGroups
      groups={[
        [onOpen && <MenuItem onSelect={onOpen}>Open step</MenuItem>],
        [
          <MenuItem
            checked={step.enabled}
            onSelect={() =>
              void actions.updateStepEnabled(step.id, !step.enabled)
            }
          >
            Enabled
          </MenuItem>,
        ],
        [
          position >= 0 && (
            <MenuItem
              disabled={position === 0}
              onSelect={() => actions.moveSequentialStep(step.id, -1)}
            >
              Move up
            </MenuItem>
          ),
          position >= 0 && (
            <MenuItem
              disabled={position === sequential.length - 1}
              onSelect={() => actions.moveSequentialStep(step.id, 1)}
            >
              Move down
            </MenuItem>
          ),
        ],
        [
          <MenuItem danger onSelect={() => void actions.removeStep(step.id)}>
            Remove step
          </MenuItem>,
        ],
      ]}
    />
  );
}

/** Mutations belong to the selected editor, including Pipeline checks. */
export default function StepControls({
  step,
  steps,
  actions,
}: {
  step: StepConfig;
  steps: StepConfig[];
  actions: StepActions;
}) {
  const [open, setOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  return (
    <div className="flex flex-wrap items-center gap-3">
      <button
        type="button"
        role="switch"
        aria-label={"Enable " + step.label}
        aria-checked={step.enabled}
        onClick={() => actions.updateStepEnabled(step.id, !step.enabled)}
        className="ui-toggle gap-2 text-ui-label"
      >
        <span aria-hidden="true" className="ui-toggle-track">
          <span className="ui-toggle-thumb" />
        </span>
        Enabled
      </button>
      <Button
        size="sm"
        ref={trigger}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        Step actions
      </Button>
      <Menu
        anchorRef={trigger}
        open={open}
        onClose={() => setOpen(false)}
        label="Step actions"
        align="end"
      >
        <StepMenuItems step={step} steps={steps} actions={actions} />
      </Menu>
    </div>
  );
}
