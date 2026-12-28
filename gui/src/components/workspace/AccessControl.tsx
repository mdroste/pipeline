// The composer's Access selector: what the assistant may do in this
// conversation, in one list with one set of names. Choosing a level saves both
// the access mode and the approval setting. The conversation arrives with the
// access mode it inherits, so the label never waits for assistant settings.
import { useEffect, useRef, useState } from "react";
import Popover from "../../ui/Popover";
import Button from "../../ui/Button";
import type { ChatApprovalMode } from "../../lib/workbench/runtimeTypes";
import {
  accessLevel,
  accessOptions,
  type AccessLevel,
  type AccessMode,
} from "./conversationAccess";
import { ChoicePanel, ClearApprovals, ComposerChip } from "./composerChoices";

export interface AccessProps {
  /** Who answers, as the transcript names it. */
  assistant: string;
  /** Whether the connection can review requests itself (not API or local). */
  reviews: boolean;
  approvalMode: ChatApprovalMode;
  /** The conversation's own access mode; null while it inherits one. */
  savedMode: AccessMode | null;
  /** The mode it inherits, which applies while it has none of its own. Null
   * when unknown: the control then names no level instead of guessing. */
  inheritedMode: AccessMode | null;
  /** Reads the conversation again as the menu opens, in case its inherited
   * access was changed outside this window. */
  onOpen?: () => void;
  /** Names where an inherited mode comes from. */
  inProject: boolean;
  disabled: boolean;
  /** A level, or "inherit" to follow the project's (or default) access again. */
  onAccessChange: (level: AccessLevel | "inherit") => void;
  onClearApprovals?: () => Promise<void>;
}

/** Calls `onOpen` each time the menu holding Access opens. */
export function useAccessOpened(open: boolean, onOpen?: () => void) {
  const opened = useRef(onOpen);
  opened.current = onOpen;
  useEffect(() => {
    if (open) opened.current?.();
  }, [open]);
}

/** The list of levels, for a menu of its own or inside the combined menu. */
export function AccessChoices({
  assistant,
  reviews,
  approvalMode,
  savedMode,
  inheritedMode,
  inProject,
  disabled,
  onAccessChange,
  onClearApprovals,
  onDone,
}: Omit<AccessProps, "onOpen"> & { onDone?: () => void }) {
  const options = accessOptions(assistant, reviews);
  const level = accessLevel(savedMode ?? inheritedMode, approvalMode, reviews);
  const source = inProject ? "project" : "default";
  return (
    <ChoicePanel<AccessLevel>
      title="Access"
      meta={savedMode ? "This conversation" : `Follows the ${source} setting`}
      disabled={disabled}
      value={level ?? ""}
      options={options.map((option) => ({
        value: option.level,
        label: option.label,
        description: option.description,
      }))}
      onChoose={(next) => {
        if (next !== level || !savedMode) onAccessChange(next);
        onDone?.();
      }}
    >
      {(savedMode || onClearApprovals) && (
        <div className="space-y-1 border-t border-line px-3 py-2">
          {savedMode && (
            <Button
              size="sm"
              variant="link"
              disabled={disabled}
              onClick={() => {
                onAccessChange("inherit");
                onDone?.();
              }}
            >
              {inProject
                ? "Use the project’s access"
                : "Use the default access"}
            </Button>
          )}
          {onClearApprovals && (
            <ClearApprovals
              disabled={disabled}
              onClearApprovals={onClearApprovals}
            />
          )}
        </div>
      )}
    </ChoicePanel>
  );
}

/** Both layouts show the full level, or just Access while it is unknown. */
export function currentAccess({
  assistant,
  reviews,
  approvalMode,
  savedMode,
  inheritedMode,
}: Omit<AccessProps, "disabled">) {
  const level = accessLevel(savedMode ?? inheritedMode, approvalMode, reviews);
  return (
    accessOptions(assistant, reviews).find((option) => option.level === level)
      ?.label ?? "Access"
  );
}

/** The Access chip under the message box and its menu. */
export default function AccessControl(props: AccessProps) {
  const { onOpen, ...choices } = props;
  const current = currentAccess(props);
  const chip = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  useAccessOpened(open, onOpen);
  return (
    <>
      <ComposerChip
        buttonRef={chip}
        label={current === "Access" ? current : `Access: ${current}`}
        text={current}
        fixed
        open={open}
        onClick={() => setOpen((value) => !value)}
      />
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={chip}
        label="Access"
        side="top"
        align="start"
        width={320}
      >
        <AccessChoices
          {...choices}
          onDone={() => {
            setOpen(false);
            chip.current?.focus();
          }}
        />
      </Popover>
    </>
  );
}
