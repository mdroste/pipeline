import Badge from "./Badge";
import { Icon } from "./icons";
import { workStatus, type WorkStatusView } from "../lib/workStatus";

/** What stands for a state in a row: a turning ring while it runs, a dashed
 * one while it waits, and a sign for how it ended or what it needs. */
function Sign({ status, state }: { status: WorkStatusView; state: string }) {
  if (status.group === "running")
    return (
      <i className="ui-status-ring animate-spin motion-reduce:animate-none" />
    );
  if (state === "paused") return <Icon name="pause" size="sm" />;
  if (status.group === "waiting")
    return <i className="ui-status-ring ui-status-ring--waiting" />;
  if (status.tone === "ok") return <Icon name="check" size="md" />;
  if (status.tone === "idle") return <Icon name="stop" size="md" />;
  return <Icon name="warning" size="md" />;
}

/**
 * The state of work the researcher waits on, in the words and colors of
 * lib/workStatus. Three forms, one vocabulary:
 *
 * - without `size`, a dot and the word, for a table cell or a header;
 * - "row", a 16px sign at the start of a list row or a step;
 * - "tab", a dot in a tab or another tight place, which pulses while the work
 *   runs.
 *
 * The last two are images named by the state. Pass label="" when text beside
 * them already says it. Work that only loads is a Spinner.
 */
export default function WorkStatus({
  state,
  size,
  label,
  unseen = false,
  className = "",
}: {
  state: string;
  size?: "row" | "tab";
  /** Replaces the state's word as the accessible name of a sign. */
  label?: string;
  /** Finished and not opened yet: a dot in place of the check. */
  unseen?: boolean;
  className?: string;
}) {
  const status = workStatus(state);
  const name = label ?? status.label;
  if (!size)
    return (
      <Badge kind={status.tone} label={name} showLabel className={className} />
    );
  if (size === "tab" || (unseen && status.tone === "ok"))
    return (
      <Badge
        kind={status.tone}
        label={name}
        className={`${size === "row" ? "ui-status-dot--row" : ""} ${
          status.group === "running" ? "ui-status-dot--live" : ""
        } ${className}`}
      />
    );
  return (
    <span
      {...(name
        ? { role: "img", "aria-label": name }
        : { "aria-hidden": true })}
      className={`ui-status-sign ui-status--${status.tone} ${className}`}
    >
      <Sign status={status} state={state} />
    </span>
  );
}
