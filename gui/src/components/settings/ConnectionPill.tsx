/**
 * A status dot and its words. The text stays neutral and only the dot carries
 * the tone, so green appears only as a status indicator. The words and tone of
 * a connection come from lib/connectionStatus.
 */
import Badge from "../../ui/Badge";
import {
  connectionPresentation,
  type ConnectionState,
  type ConnectionTone,
} from "../../lib/connectionStatus";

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
    <span className={`ui-status ${className}`}>
      <Badge kind={tone} label="" />
      {label}
    </span>
  );
  // Flex, so the wrapper is no taller than the status it announces.
  return live ? (
    <span role="status" className="inline-flex">
      {pill}
    </span>
  ) : (
    pill
  );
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
