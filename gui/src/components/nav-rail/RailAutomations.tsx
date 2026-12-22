import type { AutomationSummary } from "../../lib/automationClient";
import { router, type AppRoute } from "../../lib/router";
import { workStatus } from "../../lib/workStatus";
import Badge from "../../ui/Badge";
import type { AutomationsRailReport } from "./navRailSlot";
import { NavBand, NavChild, NavMark } from "./NavRows";
import useUnderwayAutomations from "./useUnderwayAutomations";

const automationRoute = (row: AutomationSummary): AppRoute =>
  row.kind === "research"
    ? { page: "tasks", investigationId: row.id }
    : row.kind === "discovery"
      ? { page: "tasks", discoveryId: row.id }
      : { page: "tasks", taskId: row.id };

/**
 * Automations in the sidebar: its two pages, then the automations underway.
 * All automations holds the Active and History tabs, and Schedules the
 * recurring schedules. Underway lists what needs the researcher, then what is
 * running, and each row opens that automation's details; it is left out when
 * nothing is underway. While the builder is open, no row is marked.
 */
export default function RailAutomations({
  report,
  enabled,
  pick,
  onAllAutomations,
}: {
  /** What the open Automations page reports; null on other pages. */
  report: AutomationsRailReport | null | undefined;
  /** The section or its flyout is open, so its rows are read. */
  enabled: boolean;
  /** Wraps a choice so it also closes the icon rail's flyout. */
  pick: (action?: () => void) => () => void;
  onAllAutomations: () => void;
}) {
  const rows = useUnderwayAutomations(enabled);
  const listing = report && !report.creating ? report : null;
  const isOpen = (row: AutomationSummary) =>
    listing?.open?.kind === row.kind && listing.open.id === row.id;
  return (
    <>
      <NavChild
        label="All automations"
        current={Boolean(listing && listing.view !== "scheduled")}
        onClick={pick(onAllAutomations)}
      />
      <NavChild
        label="Schedules"
        current={listing?.view === "scheduled"}
        onClick={pick(
          () => void router.navigate({ page: "tasks", view: "scheduled" }),
        )}
      />
      {rows.length > 0 && (
        <NavBand label="Underway">
          {rows.map((row) => {
            const status = workStatus(row.state, row.kind);
            return (
              <NavChild
                key={`${row.kind}:${row.id}`}
                label={row.name}
                // Its details open beside All automations, the page itself.
                current={isOpen(row) ? "open" : false}
                // The dot alone, as on conversation rows, leaves the name
                // room in a narrow sidebar; the tooltip and screen readers
                // say the status in words.
                leading={
                  <NavMark>
                    <Badge kind={status.tone} label="" />
                  </NavMark>
                }
                suffix={<span className="sr-only">, {status.label}</span>}
                title={`${row.name} · ${status.label}`}
                onClick={pick(() => void router.navigate(automationRoute(row)))}
              />
            );
          })}
        </NavBand>
      )}
    </>
  );
}
