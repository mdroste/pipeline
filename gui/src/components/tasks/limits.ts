/** The names of an automation's limits, and how they read once chosen. Every
 * builder, setup check and run pane takes them from here. They are quoted in
 * docs/automations.md. */
import { formatUsd } from "../../lib/usageEstimate";

export const MAXIMUM_ACTIONS = "Maximum actions";
export const DEADLINE_HOURS = "Deadline (hours)";
export const RUNNING_HOURS = "Running time (hours)";
export const ACTION_MINUTES = "Minutes per action";
export const API_ALLOWANCE = "API allowance (USD)";
export const NO_LIMIT = "No limit";

/** An allowance in cents, as a fact beside `API_ALLOWANCE`. */
export const allowanceText = (cents: number | null | undefined) =>
  cents == null ? NO_LIMIT : formatUsd(cents / 100);

/** The limits as facts. Leave out a limit the researcher can't choose or
 * that has its usual value. */
export function limitFacts(limits: {
  maxActions: number;
  deadlineHours: number;
  activeSeconds?: number;
  actionTimeoutSeconds?: number;
  maxApiCostCents?: number | null;
}): [label: string, value: string][] {
  const { activeSeconds, actionTimeoutSeconds } = limits;
  return [
    [MAXIMUM_ACTIONS, String(limits.maxActions)],
    ...(activeSeconds === undefined
      ? []
      : [[RUNNING_HOURS, hours(activeSeconds)] as [string, string]]),
    [DEADLINE_HOURS, String(limits.deadlineHours)],
    ...(actionTimeoutSeconds === undefined
      ? []
      : [
          [ACTION_MINUTES, String(actionTimeoutSeconds / 60)] as [
            string,
            string,
          ],
        ]),
    [API_ALLOWANCE, allowanceText(limits.maxApiCostCents)],
  ];
}
/** Seconds as hours, to a tenth. */
export const hours = (seconds: number) =>
  String(Math.round(seconds / 360) / 10);
