import { useEffect, useState } from "react";
import { listenNative } from "../../lib/nativeEvents";
import type { AutomationSummary } from "../../lib/automationClient";
import { workStatus } from "../../lib/workStatus";

/** How many underway automations the sidebar lists. */
const UNDERWAY_LIMIT = 3;
const EVENTS = [
  "tasks:changed",
  "missions:changed",
  "discovery:changed",
] as const;
/** Needs you before Running, as on the Automations page. */
const RANK: Partial<Record<string, number>> = { attention: 0, running: 1 };

/** The rows Automations → Underway lists, in order. */
function underway(rows: readonly AutomationSummary[]) {
  return rows
    .map((row) => ({ row, rank: RANK[workStatus(row.state, row.kind).group] }))
    .filter(
      (entry): entry is { row: AutomationSummary; rank: number } =>
        entry.rank !== undefined,
    )
    .sort((a, b) => a.rank - b.rank || b.row.updatedAt - a.row.updatedAt)
    .slice(0, UNDERWAY_LIMIT)
    .map(({ row }) => row);
}

/**
 * The automations that need the researcher or are running, for the sidebar.
 * It reads them only while Automations is open in the sidebar or its flyout,
 * and loads the list code on first use, so the app shell doesn't carry it.
 * Coordinator events queue one refresh. A failed read keeps the last rows;
 * the Automations page reports list errors.
 */
export default function useUnderwayAutomations(enabled: boolean) {
  const [rows, setRows] = useState<AutomationSummary[]>([]);
  useEffect(() => {
    if (!enabled) return;
    let disposed = false;
    let version = 0;
    let queued: ReturnType<typeof setTimeout> | null = null;
    const refresh = async () => {
      const mine = ++version;
      try {
        const { automationClient } = await import("../../lib/automationClient");
        const active = await automationClient.list("active");
        if (!disposed && mine === version) setRows(underway(active));
      } catch {
        /* Keep the last rows. */
      }
    };
    const queue = () => {
      if (disposed || queued) return;
      queued = setTimeout(() => {
        queued = null;
        void refresh();
      }, 180);
    };
    void refresh();
    const listeners = EVENTS.map((event) => listenNative(event, queue));
    return () => {
      disposed = true;
      if (queued) clearTimeout(queued);
      for (const unlisten of listeners) void unlisten.then((stop) => stop());
    };
  }, [enabled]);
  return rows;
}
