// The saved choice belongs to this mounted project. Background home reads
// started before a save must not reset the choice when they arrive.
import { useState, useRef, useEffect } from "react";
import { useProjectEnvironment } from "../../../lib/projectEnvironment";
import type { OverviewLayout } from "../../../lib/projectClient";
import { Icon, type IconName } from "../../../ui/icons";
import type { OverviewProps } from "./useOverviewData";

const layouts = {
  compactDesk: [
    "Compact desk",
    "grid",
    "See attention items, recent work and paper tools together.",
  ],
  actionInbox: [
    "Action inbox",
    "columns",
    "Inspect one item or change beside the list.",
  ],
  workingSet: [
    "Working set",
    "book",
    "Start with recent files, conversations and saved documents.",
  ],
  quickJump: [
    "Quick jump",
    "search",
    "Find a file, section or action with the keyboard.",
  ],
} as const satisfies Record<
  OverviewLayout,
  readonly [string, IconName, string]
>;

export function useOverviewLayout(project: OverviewProps) {
  const { embeddedDialogs, projectClient } = useProjectEnvironment();
  const [chosen, choose] = useState<OverviewLayout>();
  const saved = project.data.overviewLayout;
  const layout =
    chosen ??
    (saved && Object.keys(layouts).includes(saved) ? saved : "compactDesk");
  const [pending, setPending] = useState(false);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  const save = async (next: OverviewLayout) => {
    if (pending || next === layout) return;
    setPending(true);
    try {
      await projectClient.setOverviewLayout(project.workspaceId, next);
      if (mounted.current) choose(next);
    } catch (error) {
      if (mounted.current) project.reportError(error);
    } finally {
      if (mounted.current) setPending(false);
    }
  };
  const picker = (
    <section className="overview-picker" aria-label="Overview layout">
      <h3>Overview layout</h3>
      <p className="overview-meta">
        {embeddedDialogs
          ? "Changes last until you close the example."
          : "Saved for this project on this computer."}
      </p>
      <div className="overview-layout-options" aria-busy={pending}>
        {(Object.keys(layouts) as OverviewLayout[]).map((key) => {
          const [title, icon, description] = layouts[key];
          return (
            <button
              key={key}
              type="button"
              disabled={pending}
              aria-pressed={layout === key}
              aria-label={title}
              onClick={() => void save(key)}
            >
              <Icon name={icon} />
              <span>
                <strong>{title}</strong>
                <small>{description}</small>
              </span>
              {layout === key && <Icon name="check" />}
            </button>
          );
        })}
      </div>
    </section>
  );
  return { layout, picker };
}
