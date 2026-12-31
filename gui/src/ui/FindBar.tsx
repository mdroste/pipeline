import type { KeyboardEvent, ReactNode, Ref } from "react";
import Button from "./Button";
import IconButton from "./IconButton";
import { Icon } from "./icons";
import "./find-bar.css";

/** Where the reader is among the matches. `more` when the count was cut. */
export interface FindPosition {
  current: number;
  total: number;
  more?: boolean;
}

/**
 * The one find bar: a field, the count, previous, next and close. It only
 * draws the search and answers Enter, Shift+Enter and Escape; the pane that
 * opens it owns what is searched, ⌘F, and where focus goes on closing.
 *
 * A search that runs as you type leaves `onFind` out. One that waits to be
 * asked passes it, which adds the Find button and makes Enter run it.
 */
export default function FindBar({
  label,
  query,
  onQuery,
  found,
  busy = false,
  ready = true,
  onFind,
  onNext,
  onPrevious,
  onClose,
  inputRef,
  floating = false,
  options,
  matches,
  children,
}: {
  /** What is searched, for screen readers: "Find in report". */
  label: string;
  query: string;
  onQuery: (query: string) => void;
  /** Null until this query has been searched for. */
  found: FindPosition | null;
  busy?: boolean;
  /** False while there is nothing to search yet. */
  ready?: boolean;
  onFind?: () => void;
  onNext: () => void;
  onPrevious: () => void;
  onClose: () => void;
  inputRef?: Ref<HTMLInputElement>;
  /** Over the text at its top right. Leave it off where a match opens at the
   * top of the pane, which the bar would cover; it is then a row. */
  floating?: boolean;
  /** Choices about the search, after the field. */
  options?: ReactNode;
  /** Replaces the count, as with a menu that lists the matches. */
  matches?: ReactNode;
  /** More about the matches, on a line of its own. */
  children?: ReactNode;
}) {
  const none = !found?.total;
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    // A menu or a select inside the bar has already used its own Escape.
    if (event.defaultPrevented || event.nativeEvent.isComposing) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onClose();
    }
  };
  return (
    <div
      role="search"
      className={`ui-find-bar ${floating ? "ui-overlay-frame" : ""}`}
      data-floating={floating || undefined}
      onKeyDown={onKeyDown}
    >
      <input
        ref={inputRef}
        autoFocus
        aria-label={label}
        className="ui-input ui-find-bar-field"
        placeholder="Find…"
        autoComplete="off"
        spellCheck={false}
        value={query}
        onChange={(event) => onQuery(event.target.value)}
        onKeyDown={(event) => {
          if (event.key !== "Enter" || event.nativeEvent.isComposing) return;
          event.preventDefault();
          if (event.shiftKey) onPrevious();
          else (onFind ?? onNext)();
        }}
      />
      {options}
      {onFind && (
        <Button
          size="sm"
          disabled={busy || !ready || !query.trim()}
          onClick={onFind}
        >
          Find
        </Button>
      )}
      <span role="status" className="ui-find-bar-count">
        {busy
          ? "Finding…"
          : found && query
            ? none
              ? "No matches."
              : (matches ??
                `${found.current} of ${found.total}${found.more ? "+" : ""}`)
            : ""}
      </span>
      <IconButton
        size="sm"
        label="Previous match"
        tooltip="Previous match (Shift+Enter)"
        disabled={none}
        onClick={onPrevious}
      >
        <Icon name="arrow-up" size="md" />
      </IconButton>
      <IconButton
        size="sm"
        label="Next match"
        tooltip="Next match (Enter)"
        disabled={none}
        onClick={onNext}
      >
        <Icon name="arrow-down" size="md" />
      </IconButton>
      <IconButton
        size="sm"
        label="Close find"
        tooltip="Close find (Esc)"
        onClick={onClose}
      >
        <Icon name="close" size="md" />
      </IconButton>
      {children}
    </div>
  );
}
