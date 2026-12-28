// Pieces shared by the composer's selectors: the chip that opens each menu,
// the single-choice list inside it, the note shown while a response runs, and
// Clear saved approvals.
import { useState, type ReactNode, type RefObject } from "react";
import type { SelectOption } from "../../ui/Select";
import Button from "../../ui/Button";
import { Icon } from "../../ui/icons";
import Tooltip from "../../ui/Tooltip";
import { moveFocusInList } from "../../ui/listKeys";
import { workbenchErrorMessage } from "../../lib/workbenchError";

/** The model selector carries this mark, so a failure can open it. */
export const MODEL_CHIP_ATTRIBUTE = "data-composer-model";

export function BusyNote() {
  return (
    <p
      role="note"
      className="border-b border-line px-3 py-2 text-ui-meta text-ink-muted"
    >
      Wait for the response to finish before changing these settings.
    </p>
  );
}

export function ClearApprovals({
  disabled,
  onClearApprovals,
}: {
  disabled: boolean;
  onClearApprovals: () => Promise<void>;
}) {
  const [clearing, setClearing] = useState(false);
  const [result, setResult] = useState("");
  return (
    <>
      <Button
        size="sm"
        variant="link"
        disabled={disabled || clearing}
        onClick={async () => {
          setClearing(true);
          try {
            await onClearApprovals();
            setResult("Saved approvals cleared.");
          } catch (cause) {
            setResult(workbenchErrorMessage(cause));
          } finally {
            setClearing(false);
          }
        }}
      >
        {clearing ? "Clearing…" : "Clear saved approvals"}
      </Button>
      {result && (
        <p role="status" className="mt-1 text-ui-meta">
          {result}
        </p>
      )}
    </>
  );
}

export function ComposerChip({
  buttonRef,
  label,
  text,
  compact,
  access,
  title = text,
  warning,
  fixed = false,
  open,
  marker,
  onClick,
}: {
  buttonRef: RefObject<HTMLButtonElement | null>;
  /** Accessible name; it contains both the full and the compact text. */
  label: string;
  text: string;
  /** Shown instead of the text when the message box is narrow. */
  compact?: string;
  /** Combined selectors keep Access visible even when the model truncates. */
  access?: string;
  /** The tooltip, when it says more than the text. */
  title?: string;
  warning?: boolean;
  /** Keeps its full width; only the model selector truncates. */
  fixed?: boolean;
  open: boolean;
  /** An attribute other parts of the page find this selector by. */
  marker?: string;
  onClick: () => void;
}) {
  return (
    <Tooltip label={title}>
      <button
        ref={buttonRef}
        type="button"
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-label={label}
        data-warning={warning || undefined}
        {...(marker ? { [marker]: "" } : {})}
        onClick={onClick}
        className={`workspace-model-chip workspace-composer-chip${
          fixed ? " workspace-composer-chip--fixed" : ""
        }`}
      >
        {warning && <Icon name="warning" className="h-4 w-4 shrink-0" />}
        <span className="workspace-chip-text">
          {compact && compact !== text ? (
            <>
              <span className="workspace-chip-full">{text}</span>
              <span className="workspace-chip-compact">{compact}</span>
            </>
          ) : (
            text
          )}
        </span>
        {access && <span className="workspace-chip-access">{access}</span>}
        <Icon
          name="chevron-down"
          className="workspace-chip-chevron h-3.5 w-3.5 shrink-0"
        />
      </button>
    </Tooltip>
  );
}

const OPTION = '[role="option"]:not([aria-disabled="true"])';

/** A short single-choice list with each option's description in view. */
export function ChoicePanel<T extends string = string>({
  title,
  meta,
  disabled,
  value,
  options,
  onChoose,
  children,
}: {
  title: string;
  meta?: string;
  disabled: boolean;
  value: T | "";
  options: SelectOption<T>[];
  onChoose: (value: T) => void;
  children?: ReactNode;
}) {
  const focusable = options.some((option) => option.value === value)
    ? value
    : options[0]?.value;
  return (
    <>
      <div className="workspace-model-picker-header">
        <span className="font-medium">{title}</span>
        {meta && (
          <span className="min-w-0 truncate text-ui-meta text-ink-muted">
            {meta}
          </span>
        )}
      </div>
      {disabled && <BusyNote />}
      <div
        role="listbox"
        aria-label={title}
        className="workspace-model-list"
        onKeyDown={(event) => {
          if (event.key === "Enter" || event.key === " ") {
            event.preventDefault();
            (document.activeElement as HTMLElement | null)?.click();
          } else moveFocusInList(event, OPTION);
        }}
      >
        {options.map((option) => (
          <div
            key={option.value}
            role="option"
            tabIndex={!disabled && option.value === focusable ? 0 : -1}
            aria-selected={option.value === value}
            aria-disabled={disabled || undefined}
            data-label={option.label}
            data-autofocus={option.value === focusable ? "" : undefined}
            onClick={() => {
              if (!disabled) onChoose(option.value);
            }}
            className="workspace-model-option"
          >
            <span className="min-w-0 flex-1">
              <span className="block truncate font-medium">{option.label}</span>
              {option.description && (
                <span className="workspace-choice-description">
                  {option.description}
                </span>
              )}
            </span>
            <span className="w-4 shrink-0">
              {option.value === value && (
                <Icon name="check" className="h-4 w-4" />
              )}
            </span>
          </div>
        ))}
      </div>
      {children}
    </>
  );
}
