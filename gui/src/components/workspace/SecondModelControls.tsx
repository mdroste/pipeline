// The controls for a conversation's second model: the Second opinion button
// under the latest answer, who the next message is for, and the menus behind
// `@`. What they do is in `lib/secondModel.ts`.
import { useRef, useState, type RefObject } from "react";
import { Menu, MenuItem, MenuLabel, MenuSeparator, Popover } from "../../ui";
import { Icon } from "../../ui/icons";
import IconButton from "../../ui/IconButton";
import Tooltip from "../../ui/Tooltip";
import type { ConversationProvider } from "../../lib/workspaceProviders";
import type { Recipient, SecondKind } from "../../lib/secondModel";

/** What the conversation view needs to offer a second model. */
export interface SecondModelView {
  /** The saved second model's name. Null until one is chosen. */
  name: string | null;
  /** The conversation's own model, as the transcript names it. */
  first: string;
  /** The connections that can be the second model. */
  choices: { value: ConversationProvider; label: string }[];
  /** Makes a connection the second model. */
  choose: (provider: ConversationProvider) => void;
  /** Who the next message is for, when not the conversation's own model. */
  recipient: Recipient | null;
  setRecipient: (next: Recipient | null) => void;
  /**
   * Asks for an opinion on an answer, the latest when no ID is given, or on
   * a passage selected in it.
   */
  askOpinion: (itemId?: string, passage?: string) => void;
  /** Has the conversation's own model answer the second opinion. */
  respond: () => void;
  /** The second model's turn that is running, if one is. */
  live: SecondKind | null;
}

/** One model a message can be addressed to with `@`. */
export interface AddressChoice {
  id: string;
  label: string;
  description?: string;
}

/** The second model once chosen, then both; before that, each connection. */
export function addressChoices(
  second: Pick<SecondModelView, "name" | "choices">,
): AddressChoice[] {
  return second.name
    ? [
        { id: "second", label: second.name },
        {
          id: "both",
          label: "Both",
          description: "Each answers without seeing the other",
        },
      ]
    : second.choices.map((choice) => ({
        id: choice.value,
        label: choice.label,
      }));
}

/** Addresses the next message, choosing the second model first if need be. */
export function address(second: SecondModelView, id: string) {
  if (id === "second" || id === "both") second.setRecipient(id);
  else {
    second.choose(id as ConversationProvider);
    second.setRecipient("second");
  }
}

const ACCESS_NOTE =
  "It reads this conversation and can open project files. It cannot change them.";

/**
 * Asks the second model to check the answer above, or the passage selected in
 * an answer. Before a second model is chosen, the same button offers the
 * choice, then asks.
 */
export function SecondOpinionButton({
  second,
  disabled,
  selected,
  className = "workspace-copy-button",
  iconOnly = false,
  onMenu,
}: {
  second: SecondModelView;
  disabled: boolean;
  /** A passage selected in an answer, to ask about instead of the latest answer. */
  selected?: { itemId: string; passage: string };
  className?: string;
  /** A small icon button with a tooltip, as in a message's actions. */
  iconOnly?: boolean;
  /** Told when the choice of model opens and closes. */
  onMenu?: (open: boolean) => void;
}) {
  const trigger = useRef<HTMLButtonElement>(null);
  const [open, setOpenState] = useState(false);
  const setOpen = (next: boolean) => {
    setOpenState(next);
    onMenu?.(next);
  };
  const ask = () =>
    selected
      ? second.askOpinion(selected.itemId, selected.passage)
      : second.askOpinion();
  const what = selected ? "the selected passage" : "this answer";
  const hint = second.name
    ? `Ask ${second.name} to check ${what}`
    : `Ask another model to check ${what}`;
  return (
    <>
      {iconOnly ? (
        <IconButton
          ref={trigger}
          label="Second opinion"
          tooltip={hint}
          size="sm"
          disabled={disabled}
          aria-haspopup={second.name ? undefined : "menu"}
          aria-expanded={second.name ? undefined : open}
          onClick={() => (second.name ? ask() : setOpen(!open))}
        >
          <Icon name="review" className="h-4 w-4" />
        </IconButton>
      ) : (
        <Tooltip label={hint}>
          <button
            ref={trigger}
            type="button"
            className={className}
            disabled={disabled}
            aria-haspopup={second.name ? undefined : "menu"}
            aria-expanded={second.name ? undefined : open}
            onClick={() => (second.name ? ask() : setOpen(!open))}
          >
            <Icon name="review" className="h-4 w-4 shrink-0" />
            <span>Second opinion</span>
          </button>
        </Tooltip>
      )}
      <Menu
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={trigger}
        label="Second opinion from"
        side="top"
        align="start"
        width={280}
      >
        <MenuLabel>Second opinion from</MenuLabel>
        {second.choices.map((choice) => (
          <MenuItem
            key={choice.value}
            onSelect={() => {
              second.choose(choice.value);
              ask();
            }}
          >
            {choice.label}
          </MenuItem>
        ))}
        <p className="px-2.5 pb-1.5 pt-2 text-ui-meta text-ink-muted">
          {ACCESS_NOTE} You can change it under Model.
        </p>
      </Menu>
    </>
  );
}

/** Who the message being written is for. Removing it returns to the first model. */
export function RecipientChip({ second }: { second: SecondModelView }) {
  const { first } = second;
  if (!second.recipient) return null;
  const to = !second.name
    ? "Choose a second model"
    : second.recipient === "both"
      ? `${first} and ${second.name}`
      : second.name;
  return (
    <div className="workspace-recipient">
      <span>
        <span>{second.name ? <>To {to}</> : to}</span>
        {second.name && (
          <span className="text-ink-muted">
            {second.recipient === "both"
              ? ` · ${second.name} is read only`
              : " · Read only"}
          </span>
        )}
      </span>
      <Tooltip label={`Send to ${first} only`}>
        <button
          type="button"
          aria-label={`Send to ${first} only`}
          onClick={() => second.setRecipient(null)}
        >
          <Icon name="close" className="h-3.5 w-3.5" />
        </button>
      </Tooltip>
    </div>
  );
}

/** The models that match what follows `@`, shown while the name is typed. */
export function AddressSuggestions({
  anchorRef,
  heading,
  choices,
  index,
  onPick,
  onClose,
}: {
  anchorRef: RefObject<HTMLElement | null>;
  /** Says what choosing does: address the message, or add the model first. */
  heading: string;
  choices: AddressChoice[];
  index: number;
  onPick: (id: string) => void;
  onClose: () => void;
}) {
  return (
    <Popover
      open={choices.length > 0}
      onClose={onClose}
      anchorRef={anchorRef}
      label="Address this message to"
      role="listbox"
      side="top"
      align="start"
      width={260}
      // Typing continues in the message field.
      autoFocus={false}
      className="p-1.5"
    >
      <div
        role="presentation"
        className="px-2.5 pb-1 pt-1 text-ui-meta font-medium text-ink-muted"
      >
        {heading}
      </div>
      {choices.map((choice, position) => (
        <div
          key={choice.id}
          role="option"
          aria-selected={position === index}
          className="workspace-address-option"
          // Keeps the caret in the message field.
          onMouseDown={(event) => event.preventDefault()}
          onClick={() => onPick(choice.id)}
        >
          <span>{choice.label}</span>
          {choice.description && (
            <span className="text-ui-meta text-ink-muted">
              {choice.description}
            </span>
          )}
        </div>
      ))}
    </Popover>
  );
}

/**
 * The same choice as typing `@`, for the pointer. It stays out of the way
 * until the composer is hovered or focused.
 */
export function AddressButton({
  second,
  disabled,
}: {
  second: SecondModelView;
  disabled: boolean;
}) {
  const { first } = second;
  const trigger = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  return (
    <>
      <Tooltip label="Address this message to another model (or type @)">
        <button
          ref={trigger}
          type="button"
          className="workspace-address-button"
          aria-label="Address this message"
          aria-haspopup="menu"
          aria-expanded={open}
          data-set={second.recipient ? true : undefined}
          disabled={disabled}
          onClick={() => setOpen((value) => !value)}
        >
          @
        </button>
      </Tooltip>
      <Menu
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={trigger}
        label="Address this message"
        side="top"
        align="start"
        width={280}
      >
        {second.name ? (
          <>
            <MenuLabel>Send this message to</MenuLabel>
            <MenuItem
              checked={!second.recipient}
              onSelect={() => second.setRecipient(null)}
            >
              {first}
            </MenuItem>
            <MenuItem
              checked={second.recipient === "second"}
              onSelect={() => second.setRecipient("second")}
            >
              {second.name}
            </MenuItem>
            <MenuItem
              checked={second.recipient === "both"}
              description="Each answers without seeing the other"
              onSelect={() => second.setRecipient("both")}
            >
              Both
            </MenuItem>
            <MenuSeparator />
            <p className="px-2.5 py-1 text-ui-meta text-ink-muted">
              {second.name} is this conversation’s second model. Change it under
              Model.
            </p>
          </>
        ) : (
          <>
            <MenuLabel>Add a second model</MenuLabel>
            {second.choices.map((choice) => (
              <MenuItem
                key={choice.value}
                onSelect={() => address(second, choice.value)}
              >
                {choice.label}
              </MenuItem>
            ))}
            <p className="px-2.5 pb-1.5 pt-2 text-ui-meta text-ink-muted">
              {ACCESS_NOTE}
            </p>
          </>
        )}
      </Menu>
    </>
  );
}
