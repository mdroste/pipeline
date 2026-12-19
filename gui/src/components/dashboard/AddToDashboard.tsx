/** Save the list definition to the last selected view. Never copy list rows.
 * Pages with a "⋯" menu call addToDashboard from a menu item; other places
 * use the quiet button. */
import { useState } from "react";
import { notify } from "../DialogService";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import {
  addToActive,
  dashboardKey,
  readLayout,
  tile,
  type Tile,
} from "./layout";

export type DashboardItem = Pick<
  Tile,
  "kind" | "scope" | "query" | "archived" | "runFilter"
>;

export async function addToDashboard(item: DashboardItem) {
  try {
    const key = await dashboardKey();
    const next = addToActive(readLayout(key), {
      ...tile(item.kind, item.scope),
      ...item,
    });
    localStorage.setItem(key, JSON.stringify(next));
    notify(
      "Added to Dashboard · " +
        next.views.find((v) => v.id === next.active)?.name,
    );
  } catch (e) {
    notify("Couldn't add to Dashboard. " + workbenchErrorMessage(e));
  }
}

export default function AddToDashboard({ item }: { item: DashboardItem }) {
  const [busy, set] = useState(false);
  async function add() {
    set(true);
    try {
      await addToDashboard(item);
    } finally {
      set(false);
    }
  }
  return (
    <button
      type="button"
      className="ui-button ui-button--sm ui-button--quiet"
      disabled={busy}
      onClick={() => void add()}
    >
      Add to Dashboard
    </button>
  );
}
