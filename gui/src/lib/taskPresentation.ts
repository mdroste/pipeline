import { workStatus } from "./workStatus";
export const taskTime = (value: number | null) =>
  value === null
    ? "Waiting for input"
    : new Date(value * 1000).toLocaleString([], {
        month: "short",
        day: "numeric",
        hour: "numeric",
        minute: "2-digit",
      });
export function stateLabel(state: string) {
  return workStatus(state).label;
}
