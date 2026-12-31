/** Save the list definition to the last selected view. Never copy list rows.
 * Pages with a list offer it as "Add this list to Dashboard" in their "⋯"
 * menu. */
import { notify } from "../DialogService";
import { couldnt } from "../../lib/workbenchError";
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
    const view = next.views.find((v) => v.id === next.active)?.name;
    notify(`Added to “${view}” on Dashboard.`, "success");
  } catch (e) {
    notify(couldnt("add to Dashboard", e), "error");
  }
}
