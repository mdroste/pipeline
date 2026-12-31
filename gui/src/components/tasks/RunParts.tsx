/**
 * The parts every automation's pane shares, so a step automation, an
 * investigation and a discovery read in one order:
 *
 * 1. RunHeader: its name, its status and Close.
 * 2. Why it is where it is.
 * 3. What it needs from the researcher: its question, its shortlist, or
 *    RecoveryNotice.
 * 4. Its controls, then Results, then RunProgress.
 * 5. Its own body, then the folds: its plan, Usage, Activity log and
 *    Technical details.
 */
import type { ReactNode } from "react";
import WorkspaceMenu from "../WorkspaceMenu";
import Button from "../../ui/Button";
import { Icon } from "../../ui/icons";
import IconButton from "../../ui/IconButton";
import Notice from "../../ui/Notice";
import PaneHeader from "../../ui/PaneHeader";
import { Status, StatusDetail } from "./shared";

/** RunPane moves focus to the name for a keyboard user. */
export function RunHeader({
  title,
  state,
  kind = "task",
  closeLabel = "Close automation details",
  onClose,
}: {
  title: string;
  /** Left out while the run loads. */
  state?: string;
  /** Whose words the status's detail takes, such as "research". */
  kind?: string;
  closeLabel?: string;
  onClose: () => void;
}) {
  return (
    <PaneHeader
      title={title}
      focusable
      actions={
        <IconButton label={closeLabel} onClick={onClose}>
          <Icon name="close" />
        </IconButton>
      }
    >
      {state && (
        <div className="mt-1">
          <Status state={state} />
          <StatusDetail state={state} kind={kind} />
        </div>
      )}
    </PaneHeader>
  );
}

/** How far a run has come, on one muted line: "2 of 8 rounds · 9 of 32
 * actions". Parts that don't apply are left out. */
export function RunProgress({
  parts,
}: {
  parts: (string | false | null | undefined)[];
}) {
  const shown = parts.filter(Boolean);
  return shown.length ? <p className="ui-muted">{shown.join(" · ")}</p> : null;
}

/** A run that stopped before it finished: what happened, the one action to try
 * first, and the rest under More. */
export function RecoveryNotice({
  action,
  onAction,
  busy = false,
  more,
  children,
}: {
  action: string;
  onAction: () => void;
  busy?: boolean;
  /** MenuItems. */
  more?: ReactNode;
  /** One sentence, then anything it has to list. */
  children: ReactNode;
}) {
  return (
    <Notice
      tone="warning"
      action={
        <>
          <Button
            size="sm"
            variant="primary"
            disabled={busy}
            onClick={onAction}
          >
            {action}
          </Button>
          {more && (
            <WorkspaceMenu label="More recovery options" text="More">
              {more}
            </WorkspaceMenu>
          )}
        </>
      }
    >
      {children}
    </Notice>
  );
}
