import Badge from "../../../ui/Badge";
import { STATE_LABEL, stateTone } from "../../../lib/project-map/derive";
import type { ExhibitState } from "../../../lib/project-map/types";

/** The exhibit's state as the app's status dot and a short label. */
export function ExhibitStateBadge({ state }: { state: ExhibitState }) {
  return <Badge kind={stateTone(state)} label={STATE_LABEL[state]} showLabel />;
}
