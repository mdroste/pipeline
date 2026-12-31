import { useId, useState } from "react";
import type { ProfileSummary } from "../../lib/workflowTypes";
import { workflowDescription } from "../../lib/workflowDescriptions";
import Dialog from "../../ui/Dialog";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import Radio from "../../ui/Radio";
import Tag from "../../ui/Tag";
import "./workflow-comparison.css";

/** Side-by-side view of every workflow. Choosing a row only marks it;
 * the switch happens on "Use workflow", and errors stay inside the dialog. The
 * radios carry the choice for assistive technology; the row only styles it. */
export default function ReviewWorkflowComparison({
  profiles,
  activeId,
  disabled,
  switching,
  error,
  onSelect,
  onClose,
}: {
  profiles: ProfileSummary[];
  activeId: string;
  disabled: boolean;
  switching: boolean;
  error: string | null;
  onSelect: (id: string) => void;
  onClose: () => void;
}) {
  const name = useId();
  const [chosen, setChosen] = useState(activeId);
  const builtins = profiles.filter((p) => p.builtin);
  const own = profiles.filter((p) => !p.builtin);
  const groups: [string, ProfileSummary[]][] =
    own.length > 0
      ? [
          ["Built-in", builtins],
          ["Your workflows", own],
        ]
      : [["", profiles]];
  const chosenProfile = profiles.find((p) => p.id === chosen);
  const canUse =
    !disabled &&
    !switching &&
    chosen !== activeId &&
    !!chosenProfile &&
    !chosenProfile.invalid;

  const row = (profile: ProfileSummary) => {
    const description = workflowDescription(profile);
    const custom = description.category === "Custom";
    const unavailable = disabled || switching || !!profile.invalid;
    return (
      <tr
        key={profile.id}
        data-selected={profile.id === chosen ? "" : undefined}
        data-unavailable={profile.invalid ? "" : undefined}
        onClick={() => !unavailable && setChosen(profile.id)}
      >
        <td>
          <Radio
            name={name}
            value={profile.id}
            checked={profile.id === chosen}
            disabled={unavailable}
            onChange={setChosen}
            label={
              <>
                {profile.name}
                {profile.id === activeId && <Tag className="ml-2">Current</Tag>}
              </>
            }
            description={custom ? undefined : description.outcome}
          />
          {profile.invalid && (
            <p className="review-workflow-invalid">
              Needs repair: {profile.invalid}
            </p>
          )}
        </td>
        <td>{description.category}</td>
        <td>{description.inputs}</td>
        <td className="review-workflow-steps num">{profile.step_count}</td>
      </tr>
    );
  };

  return (
    <Dialog
      open
      title="Compare workflows"
      onClose={onClose}
      size="lg"
      inertBackground
      footer={
        <>
          {error && (
            <Notice
              variant="inline"
              tone="error"
              role="alert"
              className="mr-auto min-w-0 flex-[1_1_16rem]"
            >
              Couldn’t switch the workflow. {error}
            </Notice>
          )}
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            disabled={!canUse}
            onClick={() => onSelect(chosen)}
          >
            {switching ? "Switching…" : "Use workflow"}
          </Button>
        </>
      }
    >
      <div className="review-workflow-table-wrap">
        <table className="ui-table ui-table--rows review-workflow-table">
          <thead>
            <tr>
              <th scope="col">Workflow</th>
              <th scope="col">Type</th>
              <th scope="col">Accepts</th>
              <th scope="col" className="num">
                Steps
              </th>
            </tr>
          </thead>
          {groups.map(([label, items]) => (
            <tbody key={label || "all"}>
              {label && (
                <tr className="review-workflow-group">
                  <th scope="colgroup" colSpan={4}>
                    {label}
                  </th>
                </tr>
              )}
              {items.map(row)}
            </tbody>
          ))}
        </table>
      </div>
    </Dialog>
  );
}
