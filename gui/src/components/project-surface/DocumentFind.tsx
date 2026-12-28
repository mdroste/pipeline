import { type RefObject, useEffect, useRef, useState } from "react";
import { textSelection, type DocumentView } from "../../lib/projectClient";
import { researchClient } from "../../lib/workbench/researchClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";
import Select from "../../ui/Select";
import TextField from "../../ui/TextField";
import { Menu, MenuItem } from "../../ui/Menu";

const LIMIT = 20;
type Hit = {
  start: number;
  excerpt: string;
  line?: number;
  matchIndex?: number;
};

// Segment matches are literal. A destination is a UTF-8 byte offset within
// the full revision, including everything before the loaded segment.
function segmentHits(view: DocumentView, query: string): Hit[] {
  const literal = query.replace(/[.*+?^{}$()|[\]\\]/g, "\\$&");
  const hits: Hit[] = [];
  for (const match of view.text.matchAll(new RegExp(literal, "giu"))) {
    const index = match.index;
    const { start } = textSelection(
      view.text,
      index,
      index + match[0].length,
      view,
    );
    const before = view.text.slice(0, index);
    const after = view.text.slice(index + match[0].length);
    const prefix =
      before.length > 36
        ? "…" + before.slice(-36).replace(/^\S*\s*/, "")
        : before;
    const suffix =
      after.length > 64
        ? after.slice(0, 64).replace(/\s*\S*$/, "") + "…"
        : after;
    if (start != null)
      hits.push({
        start,
        excerpt: prefix + match[0] + suffix,
        matchIndex: prefix.length,
      });
    if (hits.length === LIMIT) break;
  }
  return hits;
}

function excerpt(hits: Hit[], index: number, query: string) {
  const { excerpt: text, matchIndex, line } = hits[index];
  const literal = query.toLowerCase();
  const lower = text.toLowerCase();
  let at = matchIndex ?? lower.indexOf(literal);
  // Whole-document search returns the same excerpt for several occurrences
  // on a short line. Mark the corresponding occurrence in each menu item.
  if (matchIndex == null) {
    for (
      let i = index - 1;
      i >= 0 && hits[i].line === line && hits[i].excerpt === text && at >= 0;
      i--
    ) {
      at = lower.indexOf(literal, at + literal.length);
    }
  }
  if (at < 0) return text;
  const end = at + query.length;
  return (
    <>
      {at > 48
        ? "…" + text.slice(at - 48, at).replace(/^\S*\s*/, "")
        : text.slice(0, at)}
      <mark className="bg-selection-soft font-semibold text-ink">
        {text.slice(at, end)}
      </mark>
      {text.slice(end)}
    </>
  );
}

export default function DocumentFind({
  input,
  workspaceId,
  revisionId,
  view,
  onJump,
  onClose,
  onError,
}: {
  input: RefObject<HTMLInputElement | null>;
  workspaceId: string;
  revisionId: string;
  view: DocumentView | null;
  onJump: (offset: number) => void;
  onClose: () => void;
  onError: (message: string) => void;
}) {
  const [query, setQuery] = useState("");
  const [scope, setScope] = useState<"document" | "segment">("document");
  const [hits, setHits] = useState<Hit[] | null>(null);
  const [busy, setBusy] = useState(false);
  const request = useRef(0);
  const resultsButton = useRef<HTMLButtonElement>(null);
  const [showMatches, setShowMatches] = useState(false);
  const [current, setCurrent] = useState(0);
  function jump(matches: Hit[], index: number) {
    if (!matches.length) return;
    const next = (index + matches.length) % matches.length;
    setCurrent(next);
    onJump(matches[next].start);
  }
  useEffect(
    () => () => {
      request.current++;
    },
    [],
  );
  const reset = () => {
    request.current++;
    setBusy(false);
    setHits(null);
    setShowMatches(false);
    setCurrent(0);
  };
  const find = async () => {
    if (!query.trim() || busy) return;
    if (hits?.length) {
      jump(hits, current + 1);
      return;
    }
    const id = ++request.current;
    setBusy(true);
    try {
      const matches =
        scope === "document"
          ? await researchClient.paperSearch(
              workspaceId,
              revisionId,
              query,
              LIMIT,
            )
          : view
            ? segmentHits(view, query)
            : [];
      if (request.current === id) {
        setHits(matches);
        jump(matches, 0);
      }
    } catch (error) {
      if (request.current === id) onError(workbenchErrorMessage(error));
    } finally {
      if (request.current === id) setBusy(false);
    }
  };
  const count = hits?.length ?? 0;
  const message = busy
    ? "Finding…"
    : !hits
      ? ""
      : count === 0
        ? "No matches."
        : count >= LIMIT
          ? "First " + count + " matches"
          : count === 1
            ? "1 match"
            : count + " matches";
  return (
    <form
      className="document-find"
      aria-label="Find in document"
      onKeyDown={(event) => {
        if (event.defaultPrevented) return;
        if (event.key === "Escape") {
          event.preventDefault();
          event.stopPropagation();
          onClose();
        }
      }}
      onSubmit={(event) => {
        event.preventDefault();
        void find();
      }}
    >
      <TextField
        ref={input}
        autoFocus
        type="search"
        label="Search document"
        hideLabel
        placeholder="Find text…"
        value={query}
        onChange={(event) => {
          setQuery(event.target.value);
          reset();
        }}
        onKeyDown={(event) => {
          if (event.key === "Enter" && hits?.length) {
            event.preventDefault();
            jump(hits, current + (event.shiftKey ? -1 : 1));
          }
        }}
        className="min-w-20 flex-1"
      />
      <Select
        label="Search scope"
        size="sm"
        value={scope}
        onChange={(value: "document" | "segment") => {
          setScope(value);
          reset();
        }}
        options={[
          { value: "document", label: "Whole document" },
          { value: "segment", label: "This segment", disabled: !view?.text },
        ]}
      />
      <span
        role="status"
        className={
          busy || (hits && !count) ? "text-ui-meta text-ink-muted" : "sr-only"
        }
      >
        {message}
      </span>
      {hits?.length ? (
        <>
          <Button
            ref={resultsButton}
            size="sm"
            variant="quiet"
            aria-label={
              "Show matches, " +
              (current + 1) +
              " of " +
              count +
              (count === LIMIT ? " or more" : "")
            }
            aria-expanded={showMatches}
            aria-haspopup="menu"
            onClick={() => setShowMatches(!showMatches)}
          >
            <span className="tabular-nums">
              {current + 1} of {count}
              {count === LIMIT ? "+" : ""}
            </span>
            <Icon name="chevron-down" size="sm" />
          </Button>
          <Menu
            open={showMatches}
            onClose={() => setShowMatches(false)}
            anchorRef={resultsButton}
            label="Matches"
            width={360}
          >
            {hits.map((hit, index) => (
              <MenuItem
                key={hit.start}
                checked={index === current}
                onSelect={() => jump(hits, index)}
              >
                {excerpt(hits, index, query)}
              </MenuItem>
            ))}
          </Menu>
          {count > 1 && (
            <>
              <IconButton
                size="sm"
                label="Previous match"
                tooltip="Previous match (Shift+Enter)"
                onClick={() => jump(hits, current - 1)}
              >
                <Icon name="arrow-up" size="sm" />
              </IconButton>
              <IconButton
                size="sm"
                label="Next match"
                tooltip="Next match (Enter)"
                onClick={() => jump(hits, current + 1)}
              >
                <Icon name="arrow-down" size="sm" />
              </IconButton>
            </>
          )}
        </>
      ) : (
        !busy && (
          <Button
            type="submit"
            size="sm"
            disabled={!query.trim()}
            onClick={() => input.current?.focus()}
          >
            Find
          </Button>
        )
      )}
      <IconButton size="sm" label="Close find" onClick={onClose}>
        <Icon name="close" size="sm" />
      </IconButton>
    </form>
  );
}
