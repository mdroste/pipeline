// Only count the available destinations when the underlying snapshot changes.
import { plural } from "../../../lib/project-overview/presentation";
import { folderRows } from "../../../lib/project-map/derive";
import type { ProjectChecks, ProjectMap } from "../../../lib/project-map/types";
import type { StatementRow } from "../../../lib/project-map/theory";
import type { ResponseCoverage } from "../../../lib/project-map/responses";
import type { IconName } from "../../../ui/icons";
import type { OverviewPanel } from "./useOverviewData";

export function paperResources(
  map: ProjectMap | null,
  checks: ProjectChecks | null,
  theory: StatementRow[],
  coverage: ResponseCoverage | null,
  stale: number,
) {
  const items: {
    panel: OverviewPanel;
    title: string;
    detail: string;
    icon: IconName;
    warning?: boolean;
  }[] = [];
  if (map?.paper) {
    items.push({
      panel: "outline",
      title: "Paper outline",
      icon: "manuscript",
      detail: plural(
        map.sections.filter((s) => s.level === 1).length,
        "section",
      ),
    });
    if (map.exhibits.length) {
      items.push({
        panel: "figures",
        title: "Tables & figures",
        icon: "table",
        detail: stale
          ? stale + " out of date"
          : plural(map.exhibits.length, "exhibit"),
        warning: !!stale,
      });
    }
    if (theory.length) {
      const reread = theory.filter((t) => t.reread.length).length;
      items.push({
        panel: "theory",
        title: "Theory",
        icon: "book",
        detail: reread
          ? reread + " to reread"
          : plural(theory.length, "statement"),
        warning: !!reread,
      });
    }
  } else if (map && map.state !== "empty" && folderRows(map).length) {
    items.push({
      panel: "folder",
      title: "Folder overview",
      icon: "folder",
      detail: plural(map.scripts.length, "script"),
    });
  }
  if (coverage?.rows.length)
    items.push({
      panel: "responses",
      title: "Responses",
      icon: "review",
      detail: coverage.unanswered
        ? coverage.unanswered + " unanswered"
        : plural(coverage.rows.length, "comment"),
      warning: !!coverage.unanswered,
    });
  if (checks?.checks.length) {
    const needs = checks.checks.filter((c) => c.status === "attention").length;
    items.push({
      panel: "checks",
      title: "Checks",
      icon: "check",
      detail: needs
        ? needs + (needs === 1 ? " needs attention" : " need attention")
        : plural(checks.checks.length, "check"),
      warning: !!needs,
    });
  }
  return items;
}
