// The one action list for a review run. History rows, the activity list in
// the sidebar, a project's Reviews and a collection's reports all show these
// items, in this order, in their ⋯ menu and on right-click. Each place passes
// the actions it can carry out, and the rest stay hidden.
import type { ReactNode } from "react";
import { copyText } from "../lib/clipboard";
import { MenuGroups, MenuItem } from "../ui";

interface Choice {
  run: () => void;
  /** Why it is unavailable right now; the item shows it, disabled. */
  blocked?: string;
  description?: ReactNode;
}

export interface RunMenuActions {
  open?: () => void;
  /** "Open progress" while the review runs. */
  openLabel?: string;
  compare?: () => void;
  /** Shows or hides the review's token counts below its row. */
  usage?: { shown: boolean; toggle: () => void };
  parsing?: { label: string; run: () => void };
  /** Cancel a running review, or take a queued one out of the queue. */
  stop?: { label: string; run: () => void };
  resume?: Choice;
  regenerate?: Choice;
  removeFromCollection?: () => void;
  inputPath?: string;
  runId?: string;
  rename?: () => void;
  dismiss?: () => void;
  trash?: () => void;
}

export default function RunMenuItems({ actions }: { actions: RunMenuActions }) {
  const {
    open,
    compare,
    usage,
    parsing,
    stop,
    resume,
    regenerate,
    removeFromCollection,
    inputPath,
    runId,
    rename,
    dismiss,
    trash,
  } = actions;
  return (
    <MenuGroups
      groups={[
        [
          open && (
            <MenuItem onSelect={open}>
              {actions.openLabel ?? "Open report"}
            </MenuItem>
          ),
          compare && <MenuItem onSelect={compare}>Compare with…</MenuItem>,
          usage && (
            <MenuItem onSelect={usage.toggle}>
              {usage.shown ? "Hide usage" : "Show usage"}
            </MenuItem>
          ),
        ],
        [
          parsing && (
            <MenuItem onSelect={parsing.run}>{parsing.label}</MenuItem>
          ),
          stop && <MenuItem onSelect={stop.run}>{stop.label}</MenuItem>,
          resume && (
            <MenuItem
              onSelect={resume.run}
              disabled={Boolean(resume.blocked)}
              description={resume.blocked ?? resume.description}
            >
              Resume unfinished steps
            </MenuItem>
          ),
          regenerate && (
            <MenuItem
              onSelect={regenerate.run}
              disabled={Boolean(regenerate.blocked)}
              description={regenerate.blocked ?? regenerate.description}
            >
              Regenerate
            </MenuItem>
          ),
          removeFromCollection && (
            <MenuItem onSelect={removeFromCollection}>
              Remove from collection
            </MenuItem>
          ),
        ],
        [
          inputPath && (
            <MenuItem onSelect={() => void copyText(inputPath, "input path")}>
              Copy input path
            </MenuItem>
          ),
          runId && (
            <MenuItem onSelect={() => void copyText(runId, "review ID")}>
              Copy review ID
            </MenuItem>
          ),
        ],
        [
          rename && <MenuItem onSelect={rename}>Rename and tag…</MenuItem>,
          dismiss && <MenuItem onSelect={dismiss}>Dismiss from list</MenuItem>,
          trash && (
            <MenuItem danger onSelect={trash}>
              Move to Trash
            </MenuItem>
          ),
        ],
      ]}
    />
  );
}
