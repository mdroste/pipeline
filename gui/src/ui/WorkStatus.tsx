import Badge from "./Badge";
import { workStatus } from "../lib/workStatus";
export default function WorkStatus({
  state,
  className = "",
}: {
  state: string;
  className?: string;
}) {
  const status = workStatus(state);
  return (
    <Badge
      kind={status.tone}
      label={status.label}
      showLabel
      className={className}
    />
  );
}
