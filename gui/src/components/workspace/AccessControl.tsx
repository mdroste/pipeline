// The composer's Access selector: what the assistant may do in this
// conversation, in one list with one set of names. Choosing a level saves both
// the access mode and the approval setting. An inherited access mode is read
// only when the menu opens, so plain chat loads no assistant settings.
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
  /** Whether the connection asks before tool use (not API or local). */
  approvals: boolean;
  approvalMode: ChatApprovalMode;
  /** The conversation's own access mode; null while it inherits one. */
  savedMode: AccessMode | null;
  /** Reads the inherited access mode, when the menu opens. */
  loadInheritedMode?: () => Promise<AccessMode | null>;
  /** The conversation; an inherited mode read for another one is dropped. */
  scope: string;
  /** Names where an inherited mode comes from. */
  inProject: boolean;
  disabled: boolean;
  /** A level, or "inherit" to follow the project's (or default) access again. */
  onAccessChange: (level: AccessLevel | "inherit") => void;
  onClearApprovals?: () => Promise<void>;
}

/**
 * The inherited mode, read each time the menu opens and kept for the chip
 * until another conversation is shown.
 */
export function useInheritedMode(
  open: boolean,
  scope: string,
  savedMode: AccessMode | null,
  load?: () => Promise<AccessMode | null>,
) {
  const [inherited, setInherited] = useState<{
    scope: string;
    mode: AccessMode | null;
  } | null>(null);
  const loader = useRef(load);
  loader.current = load;
  useEffect(() => {
    if (!open || savedMode || !loader.current) return;
    let live = true;
    void Promise.resolve()
      .then(loader.current)
      .then((mode) => {
        if (live) setInherited({ scope, mode: mode ?? null });
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [open, scope, savedMode]);
  return savedMode || inherited?.scope !== scope ? null : inherited.mode;
}

/** The list of levels, for a menu of its own or inside the combined menu. */
export function AccessChoices({
  assistant,
  approvals,
  approvalMode,
  savedMode,
  inherited,
  inProject,
  disabled,
  onAccessChange,
  onClearApprovals,
  onDone,
}: Omit<AccessProps, "loadInheritedMode" | "scope"> & {
  inherited: AccessMode | null;
  onDone?: () => void;
}) {
  const options = accessOptions(assistant, approvals);
  const level = accessLevel(savedMode ?? inherited, approvalMode, approvals);
  const source = inProject ? "project" : "default";
  return (
    <ChoicePanel<AccessLevel>
      title="Access"
      meta={savedMode ? "This conversation" : `Follows the ${source} setting`}
      disabled={disabled}
      value={level}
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
      {(savedMode || (approvals && onClearApprovals)) && (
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
          {approvals && onClearApprovals && (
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

/** The Access chip under the message box and its menu. */
export default function AccessControl(props: AccessProps) {
  const { assistant, approvals, approvalMode, savedMode } = props;
  const chip = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const inherited = useInheritedMode(
    open,
    props.scope,
    savedMode,
    props.loadInheritedMode,
  );
  const options = accessOptions(assistant, approvals);
  const level = accessLevel(savedMode ?? inherited, approvalMode, approvals);
  const current = options.find((option) => option.level === level)!;
  return (
    <>
      <ComposerChip
        buttonRef={chip}
        label={`Access: ${current.label}`}
        text={current.label}
        compact={current.short}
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
          {...props}
          inherited={inherited}
          onDone={() => {
            setOpen(false);
            chip.current?.focus();
          }}
        />
      </Popover>
    </>
  );
}
