import { dateTimeLabel } from "./time";
import { workStatus } from "./workStatus";

/** An automation's time, which its records keep in seconds. Empty when there
 * is none, so leave out the row or the words around it. */
export const taskTime = (seconds: number | null | undefined) =>
  dateTimeLabel(seconds == null ? null : seconds * 1000);
export function stateLabel(state: string) {
  return workStatus(state).label;
}
