import { useId, useState } from "react";
import type { ProfileSummary } from "../../lib/workflowTypes";
import { workflowDescription } from "../../lib/workflowDescriptions";
import ReportIssueLink from "../ReportIssueLink";
import Dialog from "../../ui/Dialog";
import Button from "../../ui/Button";

/** Side-by-side view of every review design. Choosing a row only marks it;
 * the switch happens on "Use design", and errors stay inside the dialog. The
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
          ["Your designs", own],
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
    const id = `${name}-${profile.id}`;
    return (
      <tr
        key={profile.id}
        data-chosen={profile.id === chosen ? "" : undefined}
        data-unavailable={profile.invalid ? "" : undefined}
        onClick={() => !unavailable && setChosen(profile.id)}
      >
        <td>
          <div className="review-design-name">
            <input
              id={id}
              type="radio"
              name={name}
              value={profile.id}
              checked={profile.id === chosen}
              disabled={unavailable}
              onChange={() => setChosen(profile.id)}
            />
            <div>
              <label htmlFor={id}>
                {profile.name}
                {profile.id === activeId && (
                  <span className="review-design-current">Current</span>
                )}
              </label>
              {!custom && <p>{description.outcome}</p>}
              {profile.invalid && (
                <p className="review-design-invalid">
                  Needs repair: {profile.invalid}
                </p>
              )}
            </div>
          </div>
        </td>
        <td>{description.category}</td>
        <td>{description.inputs}</td>
        <td className="review-design-steps">{profile.step_count}</td>
      </tr>
    );
  };

  return (
    <Dialog
      open
      title="Compare review designs"
      onClose={onClose}
      size="lg"
      inertBackground
      footer={
        <>
          {error && (
            <p role="alert" className="review-dialog-error mr-auto">
              Couldn’t switch the review design. {error}
              <ReportIssueLink />
            </p>
          )}
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            disabled={!canUse}
            onClick={() => onSelect(chosen)}
          >
            {switching ? "Switching…" : "Use design"}
          </Button>
        </>
      }
    >
      <div className="review-design-table-wrap">
        <table className="review-design-table">
          <thead>
            <tr>
              <th scope="col">Design</th>
              <th scope="col">Type</th>
              <th scope="col">Accepts</th>
              <th scope="col" className="review-design-steps">
                Steps
              </th>
            </tr>
          </thead>
          {groups.map(([label, items]) => (
            <tbody key={label || "all"}>
              {label && (
                <tr className="review-design-group">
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
