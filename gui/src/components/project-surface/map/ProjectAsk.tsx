// Ask (Ctrl/Cmd+J): a question for a new conversation, with `@` mentions that
// carry what the map knows about a table, section or file, suggestions drawn
// from where the project stands, places to jump to, and recipes. Nothing is
// sent until the researcher chooses a row; a chosen question opens as a draft.

import { Fragment, useEffect, useId, useMemo, useState } from "react";
import { createPortal } from "react-dom";
import useModalDialog from "../../../hooks/useModalDialog";
import useProjectMap from "../../../hooks/useProjectMap";
import type { ContextItem } from "../../../lib/deskClient";
import type { Application, ProjectRecord } from "../../../lib/projectTypes";
import {
  askEntries,
  withoutTypedMention,
  type AskEntry,
} from "../../../lib/project-map/ask";
import { responseCoverage } from "../../../lib/project-map/responses";
import {
  mentionPrompt,
  mentions as mapMentions,
  suggestions as mapSuggestions,
  type Mention,
} from "../../../lib/project-map/suggest";
import { theoryRows } from "../../../lib/project-map/theory";
import type { OverviewAction } from "../../../lib/project-overview/types";
import { captureSourceContext } from "../../../lib/researchContext";
import { studioClient } from "../../../lib/studioClient";
import type { ResponseRecord } from "../../../lib/studioTypes";
import { recipeClient } from "../../../lib/workbench/recipeClient";
import type { ResearchRecipe } from "../../../lib/workbench/releaseTypes";
import EmptyState from "../../../ui/EmptyState";
import { Icon } from "../../../ui/icons";
import IconButton from "../../../ui/IconButton";
import Spinner from "../../../ui/Spinner";
import TextField from "../../../ui/TextField";
import "./ProjectTools.css";

/** Files given to a conversation as sources, at most. */
const MAX_SOURCES = 4;

export default function ProjectAsk({
  workspaceId,
  output,
  root,
  stamp,
  applications,
  active,
  onConversation,
  onOpen,
  reportError,
}: {
  workspaceId: string;
  output?: string;
  root: string | null;
  stamp: unknown;
  applications: ProjectRecord<Application>[];
  /** The project is on screen, so the shortcut belongs to it. */
  active: boolean;
  onConversation: (text: string, context: ContextItem[]) => Promise<void>;
  onOpen: (action: OverviewAction) => void;
  reportError: (cause: unknown) => void;
}) {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    if (!active) return;
    const onKey = (event: KeyboardEvent) => {
      if (
        !event.defaultPrevented &&
        !document.querySelector(
          '[aria-modal="true"]:not(.project-ask), dialog[open]:not(.project-ask)',
        ) &&
        (event.ctrlKey || event.metaKey) &&
        !event.altKey &&
        !event.shiftKey &&
        event.key.toLowerCase() === "j"
      ) {
        event.preventDefault();
        setOpen((value) => !value);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [active]);
  useEffect(() => {
    if (!active) setOpen(false);
  }, [active]);
  if (!open) return null;
  return (
    <AskPalette
      workspaceId={workspaceId}
      output={output}
      root={root}
      stamp={stamp}
      applications={applications}
      onClose={() => setOpen(false)}
      onConversation={onConversation}
      onOpen={onOpen}
      reportError={reportError}
    />
  );
}

function AskPalette({
  workspaceId,
  output,
  root,
  stamp,
  applications,
  onClose,
  onConversation,
  onOpen,
  reportError,
}: {
  workspaceId: string;
  output?: string;
  root: string | null;
  stamp: unknown;
  applications: ProjectRecord<Application>[];
  onClose: () => void;
  onConversation: (text: string, context: ContextItem[]) => Promise<void>;
  onOpen: (action: OverviewAction) => void;
  reportError: (cause: unknown) => void;
}) {
  const title = useId();
  const dialog = useModalDialog<HTMLDivElement>(onClose, true, true);
  const { map } = useProjectMap({
    workspaceId,
    root,
    enabled: !output || /\.(tex|qmd|rmd|docx)$/i.test(output),
    stamp,
    output,
  });
  const [text, setText] = useState("");
  const [chosen, setChosen] = useState<Mention[]>([]);
  const [index, setIndex] = useState(0);
  const [busy, setBusy] = useState(false);
  const [recipes, setRecipes] = useState<ResearchRecipe[]>([]);
  const [responses, setResponses] = useState<ProjectRecord<ResponseRecord>[]>(
    [],
  );
  useEffect(() => {
    let live = true;
    void recipeClient
      .listRecipes(workspaceId)
      .then((found) => live && setRecipes(found))
      .catch(() => undefined);
    void studioClient
      .records(workspaceId, "response")
      .then(
        (found) =>
          live && setResponses(found as ProjectRecord<ResponseRecord>[]),
      )
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [workspaceId]);

  const allMentions = useMemo(() => mapMentions(map), [map]);
  const suggested = useMemo(
    () =>
      mapSuggestions({
        map,
        unanswered: responses.length
          ? responseCoverage(responses, applications, map).unanswered
          : 0,
        theory: map ? theoryRows(map) : [],
      }),
    [map, responses, applications],
  );
  const entries = askEntries({
    text,
    suggestions: suggested,
    mentions: allMentions.filter(
      (item) => !chosen.some((picked) => picked.id === item.id),
    ),
    recipes,
  });
  const selected = Math.min(index, entries.length - 1);

  const send = async (prompt: string, files: string[]) => {
    setBusy(true);
    try {
      const context = (
        await Promise.all(
          [...new Set(output ? [output, ...files] : files)]
            .slice(0, MAX_SOURCES)
            .map((path) =>
              captureSourceContext(workspaceId, {
                path,
                expectedHash: null,
                checkpointId: null,
                selection: null,
              }).catch((cause) => {
                if (path === output) throw cause;
                return [];
              }),
            ),
        )
      ).flat();
      onClose();
      await onConversation(prompt, context);
    } catch (cause) {
      reportError(cause);
    } finally {
      setBusy(false);
    }
  };
  const choose = (entry: AskEntry) => {
    if (entry.kind === "mention" && entry.group === "Mention") {
      setChosen((current) => [...current, entry.mention]);
      setText(withoutTypedMention(text));
      setIndex(0);
      return;
    }
    if (entry.kind === "mention") {
      onClose();
      onOpen(entry.mention.action);
      return;
    }
    if (entry.kind === "suggestion") {
      void send(entry.suggestion.prompt, entry.suggestion.files);
      return;
    }
    if (entry.kind === "recipe") {
      void send(
        `${entry.recipe.name}\n\n${entry.recipe.instructions.trim()}`,
        [],
      );
      return;
    }
    if (!map) {
      void send(text.trim(), []);
      return;
    }
    const { prompt, files } = mentionPrompt(map, text, chosen);
    void send(prompt, files);
  };

  return createPortal(
    <div
      className="workspace-picker-backdrop"
      onPointerDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        ref={dialog}
        role="dialog"
        aria-modal="true"
        aria-labelledby={title}
        className="workspace-tool-picker ui-overlay-frame project-ask"
        tabIndex={-1}
      >
        <div className="workspace-picker-heading ui-overlay-header">
          <h2 id={title}>Ask about this project</h2>
          <IconButton label="Close Ask" onClick={onClose}>
            <Icon name="close" />
          </IconButton>
        </div>
        {output && (
          <p className="text-ui-meta text-ink-muted">Source file · {output}</p>
        )}
        {chosen.length > 0 && (
          <ul className="project-ask-mentions" aria-label="Mentioned">
            {chosen.map((item) => (
              <li key={item.id}>
                <span>@{item.label}</span>
                <IconButton
                  size="sm"
                  label={`Remove ${item.label}`}
                  onClick={() =>
                    setChosen((current) =>
                      current.filter((picked) => picked.id !== item.id),
                    )
                  }
                >
                  <Icon name="close" />
                </IconButton>
              </li>
            ))}
          </ul>
        )}
        <TextField
          label="Question"
          hideLabel
          className="mx-4 my-3"
          data-autofocus
          role="combobox"
          aria-expanded="true"
          aria-autocomplete="list"
          aria-controls={`${title}-results`}
          aria-activedescendant={
            selected >= 0 ? `${title}-row-${selected}` : undefined
          }
          placeholder="Ask a question, or type @ to mention a table, section or file"
          value={text}
          disabled={busy}
          onChange={(event) => {
            setText(event.target.value);
            setIndex(0);
          }}
          onKeyDown={(event) => {
            if (event.nativeEvent.isComposing || event.keyCode === 229) return;
            if (event.key === "ArrowDown" || event.key === "ArrowUp") {
              event.preventDefault();
              setIndex((value) =>
                Math.max(
                  0,
                  Math.min(
                    entries.length - 1,
                    value + (event.key === "ArrowDown" ? 1 : -1),
                  ),
                ),
              );
            } else if (event.key === "Enter" && entries[selected]) {
              event.preventDefault();
              choose(entries[selected]);
            } else if (event.key === "Backspace" && !text && chosen.length) {
              setChosen((current) => current.slice(0, -1));
            }
          }}
        />
        <div
          id={`${title}-results`}
          role="listbox"
          aria-label="Questions and places"
          className="workspace-picker-results"
        >
          {entries.map((entry, row) => (
            <Fragment key={entry.id}>
              {entries[row - 1]?.group !== entry.group && (
                <div
                  role="presentation"
                  className="px-3 pt-3 pb-1 text-ui-label font-semibold"
                >
                  {entry.group}
                </div>
              )}
              <button
                type="button"
                role="option"
                id={`${title}-row-${row}`}
                aria-selected={row === selected}
                tabIndex={-1}
                data-highlighted={row === selected}
                disabled={busy}
                onClick={() => choose(entry)}
              >
                <span className="search-result-label">{entry.label}</span>
                <small>{entry.hint}</small>
              </button>
            </Fragment>
          ))}
          {!entries.length &&
            (text.includes("@") || map ? (
              <EmptyState
                compact
                title={
                  text.includes("@")
                    ? "No matches."
                    : "Type a question to ask it in a new conversation."
                }
              />
            ) : (
              <Spinner label="Reading the project…" />
            ))}
        </div>
      </div>
    </div>,
    document.body,
  );
}
