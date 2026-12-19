/**
 * Status pills built on ui/Badge. The text stays neutral and only the dot
 * carries the tone, so green appears only as a status indicator. The words
 * and tone of a connection come from lib/connectionStatus.
 */
import Badge from "../../ui/Badge";
import {
  connectionPresentation,
  type ConnectionState,
  type ConnectionTone,
} from "../../lib/connectionStatus";
import "./ConnectionPill.css";

export function StatusPill({
  tone,
  label,
  live = false,
  className = "",
}: {
  tone: ConnectionTone;
  label: string;
  /** Announce changes; use for a status that updates in place. */
  live?: boolean;
  className?: string;
}) {
  const pill = (
    <Badge
      kind={tone}
      label={label}
      showLabel
      className={`status-pill ${className}`}
    />
  );
  return live ? <span role="status">{pill}</span> : pill;
}

export default function ConnectionPill({
  state,
  live = false,
  className,
}: {
  state: ConnectionState;
  live?: boolean;
  className?: string;
}) {
  const { tone, label } = connectionPresentation(state);
  return (
    <StatusPill tone={tone} label={label} live={live} className={className} />
  );
}
