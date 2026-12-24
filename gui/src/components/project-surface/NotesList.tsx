// The one notes list. The Notes page shows it in full; the Overview's project
// context shows it compact, with condensed cards and the brief first. Both
// have the same search, filters, actions and state words (noteStateLabel), and
// both read and write the same project notes. A note the researcher adds is
// Saved at once; the assistant's proposals stay Suggested until accepted.
import CollectionToolbar from "./CollectionToolbar";
import { useComposerRequest } from "./composerRequest";
import { useProjectEnvironment } from "../../lib/projectEnvironment";
import { useEffect, useRef, useState } from "react";
import type { ResearchNote } from "../../lib/workbench/researchTypes";
import {
  ContextMenu,
  useContextMenu,
  type ContextMenuController,
} from "../../ui/ContextMenu";
import Button from "../../ui/Button";
import EmptyState from "../../ui/EmptyState";
import Checkbox from "../../ui/Checkbox";
import Notice from "../../ui/Notice";
import Select from "../../ui/Select";
import useRouteSnapshot from "../../hooks/useRouteSnapshot";
import { importedLabel } from "../research-panel/format";
import NoteMenuItems, { type NoteMenuActions } from "./NoteMenuItems";
import {
  NOTE_KINDS,
  muted,
  formatDate,
  noteKindLabel,
  noteStateLabel,
  op,
  type SurfaceApi,
} from "./shared";

const FILTERS = [
  { value: "current", label: "Current" },
  { value: "suggested", label: "Suggested" },
  { value: "all", label: "All" },
  { value: "retired", label: "No longer current" },
];
const BRIEF_FILTER = { value: "brief", label: "In brief" };

export function NoteCard({
  note,
  api,
  condensed = false,
  selected = false,
  menu,
}: {
  note: ResearchNote;
  api: SurfaceApi;
  condensed?: boolean;
  selected?: boolean;
  /** The list's right-click menu, opened with this note's actions. */
  menu?: ContextMenuController<NoteMenuActions>;
}) {
  const { researchClient, projectClient } = useProjectEnvironment();
  const { data, run, saveSettings } = api;
  const brief = data.settings.body.briefNoteIds;
  const excluded = data.settings.body.excludedNoteIds;
  const [editing, setEditing] = useState(false);
  const [expanded, setExpanded] = useState(!condensed || selected);
  const opened = useRef(!condensed || selected);
  if (expanded) opened.current = true;
  useEffect(() => {
    if (selected) setExpanded(true);
  }, [selected]);
  const [body, setBody] = useState(note.body);
  // The text the edit began from. Another window or computer can save the note
  // meanwhile, and this list then shows the newer text.
  const [basis, setBasis] = useState(note.body);
  const [changed, setChanged] = useState(false);
  const [saving, setSaving] = useState(false);
  const saveBody = async () => {
    if (saving || !body.trim()) return;
    if (note.body !== basis) {
      // Shown first. Saving again replaces a text the researcher has seen.
      setBasis(note.body);
      setChanged(true);
      return;
    }
    setSaving(true);
    await run(async () => {
      await researchClient.updateNote({
        noteId: note.id,
        expectedRevision: note.revision,
        body: body.trim(),
        operationId: op(),
      });
      setEditing(false);
    });
    setSaving(false);
  };
  const update = (patch: { state?: "accepted" | "rejected" | "retired" }) =>
    run(() =>
      researchClient.updateNote({
        noteId: note.id,
        expectedRevision: note.revision,
        operationId: op(),
        ...patch,
      }),
    );
  const startEdit = () => {
    if (editing) return;
    setExpanded(true);
    setBody(note.body);
    setBasis(note.body);
    setChanged(false);
    setEditing(true);
  };
  const inBrief = brief.includes(note.id) || note.pinned;
  const setInBrief = (checked: boolean) =>
    void run(async () => {
      if (note.pinned && !checked)
        await researchClient.updateNote({
          noteId: note.id,
          expectedRevision: note.revision,
          pinned: false,
          operationId: op(),
        });
      await projectClient.mutate(api.workspaceId, {
        action: "saveHome",
        expectedRevision: data.settings.revision,
        settings: {
          ...data.settings.body,
          briefNoteIds: checked
            ? [...new Set([...brief, note.id])]
            : brief.filter((id) => id !== note.id),
        },
      });
    });
  const earlier = (data.noteHistory ?? []).filter(
    (item) => item.noteId === note.id && item.details.previous,
  );
  const hidden = excluded.includes(note.id);
  const setHidden = (checked: boolean) =>
    void saveSettings({
      excludedNoteIds: checked
        ? [...excluded, note.id]
        : excluded.filter((id) => id !== note.id),
    });
  const proposed = note.state === "proposed";
  const accepted = note.state === "accepted";
  const retire = () => void update({ state: "retired" });
  const restore = () => void update({ state: "accepted" });
  const actions: NoteMenuActions = {
    edit: accepted && !editing ? startEdit : undefined,
    accept: proposed ? () => void update({ state: "accepted" }) : undefined,
    reject: proposed ? () => void update({ state: "rejected" }) : undefined,
    retire: accepted && !editing ? retire : undefined,
    restore: note.state === "retired" ? restore : undefined,
    text: note.body,
    brief: accepted
      ? { checked: inBrief, toggle: () => setInBrief(!inBrief) }
      : undefined,
    hidden: accepted
      ? { checked: hidden, toggle: () => setHidden(!hidden) }
      : undefined,
  };
  return (
    <div
      data-note-id={note.id}
      tabIndex={-1}
      aria-current={selected ? "location" : undefined}
      className={`rounded-ui-md border border-line bg-surface p-3 ${selected && !condensed ? "ui-search-target" : ""}`}
      onContextMenu={menu?.onContextMenu(actions)}
      onKeyDown={(event) => {
        if (event.target === event.currentTarget)
          menu?.onMenuKey(actions, event);
      }}
    >
      <div className={`flex flex-wrap items-center gap-x-2 ${muted}`}>
        <span className="font-medium">{noteKindLabel(note.kind)}</span>
        <span>· {noteStateLabel(note.state)}</span>
        {note.importedStatus && <span>· Imported</span>}
        {hidden && <span>· Hidden from assistant</span>}
        {inBrief && <span>· In brief</span>}
        {condensed ? (
          <button
            className="ui-button ui-button--quiet ui-button--sm ml-auto"
            aria-expanded={expanded}
            onClick={() => setExpanded(!expanded)}
          >
            {expanded ? "Close note" : "Open note"}
          </button>
        ) : (
          <span className="ml-auto">{formatDate(note.updatedAt)}</span>
        )}
      </div>
      {note.importedStatus && (
        <p className="text-ui-meta text-warning">
          {importedLabel(note.importedStatus)}
        </p>
      )}
      {condensed && !expanded && (
        <p className="my-1 line-clamp-2 text-ui-label">
          {note.body.slice(0, 180)}
        </p>
      )}
      {opened.current && (
        <div hidden={!expanded}>
          {editing ? (
            <form
              className="my-3 space-y-3"
              onSubmit={(e) => {
                e.preventDefault();
                void saveBody();
              }}
            >
              <label className="block text-ui-label">
                Edit note
                <textarea
                  className="ui-input mt-2"
                  rows={4}
                  disabled={saving}
                  value={body}
                  onChange={(e) => setBody(e.target.value)}
                  autoFocus
                />
              </label>
              {changed && (
                <Notice
                  tone="warning"
                  role="alert"
                  title="This note changed while you were editing it."
                >
                  <p className="whitespace-pre-wrap">{note.body}</p>
                  <p>Choose Save changes again to replace this text.</p>
                </Notice>
              )}
              <div className="flex gap-2">
                <button
                  className="ui-button ui-button--primary"
                  disabled={saving || !body.trim()}
                >
                  {saving ? "Saving…" : "Save changes"}
                </button>
                <button
                  type="button"
                  className="ui-button"
                  disabled={saving}
                  onClick={() => setEditing(false)}
                >
                  Cancel
                </button>
              </div>
            </form>
          ) : (
            <p className="my-2 whitespace-pre-wrap text-sm">{note.body}</p>
          )}
          {earlier.length > 0 && (
            <details className={`my-2 ${muted}`}>
              <summary className="cursor-pointer">Earlier wording</summary>
              {earlier.map((item, index) => (
                <div key={index} className="mt-2">
                  <p>{formatDate(item.createdAt)}</p>
                  <p className="whitespace-pre-wrap text-ink">
                    {item.details.previous!.body}
                  </p>
                </div>
              ))}
            </details>
          )}
          {proposed && (
            <div className="flex gap-2">
              <button
                type="button"
                className="ui-button ui-button--sm"
                onClick={() => void update({ state: "accepted" })}
              >
                Accept
              </button>
              <button
                type="button"
                className="ui-button ui-button--sm"
                onClick={() => void update({ state: "rejected" })}
              >
                Decline
              </button>
            </div>
          )}
          {accepted && (
            <div className={`flex flex-wrap items-center gap-4 ${muted}`}>
              {!editing && (
                <>
                  <Button variant="quiet" size="sm" onClick={startEdit}>
                    Edit note
                  </Button>
                  <Button variant="quiet" size="sm" onClick={retire}>
                    Mark no longer current
                  </Button>
                </>
              )}
              <Checkbox
                label="Pin in project brief"
                checked={inBrief}
                onChange={(checked) => setInBrief(checked)}
              />
              <Checkbox
                label="Hide from the assistant"
                checked={hidden}
                onChange={(checked) => setHidden(checked)}
              />
            </div>
          )}
          {note.state === "retired" && (
            <Button size="sm" onClick={restore}>
              Make current again
            </Button>
          )}
        </div>
      )}
    </div>
  );
}

/** Keeps a note mounted once shown, so an unsaved edit survives a filter. */
function RetainedNote({
  visible,
  ...card
}: Parameters<typeof NoteCard>[0] & { visible: boolean }) {
  const visited = useRef(false);
  if (visible) visited.current = true;
  return visited.current ? (
    <div hidden={!visible}>
      <NoteCard {...card} />
    </div>
  ) : null;
}

type NotesListProps = SurfaceApi & {
  /** The Overview's project context: condensed cards, the brief first. */
  compact?: boolean;
  /** The document a new note belongs to, if any. */
  paperId?: string | null;
  selectedNoteId?: string;
  /** Bumped on every request to show a note, so the same note can be asked for again. */
  selectedNoteRequest?: number;
};

/** The Notes page: the full list, following a link to one of its notes. */
export function NotesPage(
  props: Omit<
    NotesListProps,
    "compact" | "selectedNoteId" | "selectedNoteRequest"
  >,
) {
  const { route, revision } = useRouteSnapshot();
  const linked =
    route.page === "workspace" &&
    route.projectId === props.workspaceId &&
    route.destination === "memory"
      ? route.noteId
      : undefined;
  return (
    <NotesList
      {...props}
      selectedNoteId={linked}
      selectedNoteRequest={linked ? revision : undefined}
    />
  );
}

export default function NotesList(props: NotesListProps) {
  const { researchClient } = useProjectEnvironment();
  const { data, workspaceId, run, compact = false } = props;
  const [noteBody, setNoteBody] = useState("");
  const [noteKind, setNoteKind] = useState<ResearchNote["kind"]>("question");
  const [composing, setComposing] = useState(false);
  // Overview's Add → Note opens the Notes page's form with the cursor in it.
  const composer = useRef<HTMLTextAreaElement>(null);
  const [focusRequest, setFocusRequest] = useState(0);
  useComposerRequest(
    workspaceId,
    "note",
    () => {
      setComposing(true);
      setFocusRequest((n) => n + 1);
    },
    !compact,
  );
  useEffect(() => {
    if (focusRequest) composer.current?.focus();
  }, [focusRequest]);
  const [filter, setFilter] = useState(compact ? "brief" : "current");
  const [query, setQuery] = useState("");
  const notesRoot = useRef<HTMLElement>(null);
  const noteMenu = useContextMenu<NoteMenuActions>();
  const selectedId = props.selectedNoteId;
  const request = props.selectedNoteRequest;
  const found = data.notes.some((item) => item.id === selectedId);
  useEffect(() => {
    if (selectedId) setFilter("all");
  }, [selectedId, request]);
  const followed = useRef<unknown>(null);
  useEffect(() => {
    if (!selectedId || filter !== "all" || followed.current === request) return;
    const target = Array.from(
      notesRoot.current?.querySelectorAll<HTMLElement>("[data-note-id]") ?? [],
    ).find((element) => element.dataset.noteId === selectedId);
    if (!target) return;
    followed.current = request;
    target.scrollIntoView?.({ block: compact ? "nearest" : "center" });
    if (!compact) target.focus({ preventScroll: true });
  }, [selectedId, request, filter, found, compact]);
  const visibleNotes = data.notes.filter((item) => {
    const matches =
      filter === "all" ||
      (filter === "current"
        ? ["accepted", "proposed"].includes(item.state)
        : filter === "suggested"
          ? item.state === "proposed"
          : filter === "brief"
            ? item.state === "accepted" &&
              (data.settings.body.briefNoteIds.includes(item.id) || item.pinned)
            : item.state === filter);
    return (
      matches &&
      `${item.body} ${noteKindLabel(item.kind)}`
        .toLocaleLowerCase()
        .includes(query.trim().toLocaleLowerCase())
    );
  });
  const add = () =>
    void run(async () => {
      await researchClient.createNote({
        workspaceId,
        paperId: props.paperId ?? null,
        kind: noteKind,
        body: noteBody,
        state: "accepted",
        origin: "user",
        pinned: compact && filter === "brief",
        operationId: op(),
      });
      setNoteBody("");
      setComposing(false);
    });
  return (
    <section
      ref={notesRoot}
      aria-label="Notes"
      className={`space-y-3 ${compact ? "overview-notes" : ""}`}
    >
      {selectedId && !compact && !found && (
        <Notice tone="warning" role="status">
          The linked note isn’t in this project’s notes. It may still be loading
          or may have been removed.
        </Notice>
      )}
      <CollectionToolbar
        label="Notes"
        query={query}
        onQuery={setQuery}
        filter={filter}
        onFilter={setFilter}
        count={visibleNotes.length}
        filters={compact ? [BRIEF_FILTER, ...FILTERS] : FILTERS}
        onAdd={() => setComposing(!composing)}
      />
      <form
        hidden={!composing}
        className="space-y-2"
        onSubmit={(event) => {
          event.preventDefault();
          if (noteBody.trim()) add();
        }}
      >
        <div className="flex flex-wrap gap-2 sm:flex-nowrap">
          <Select
            label="Note type"
            value={noteKind}
            options={NOTE_KINDS.map(([value, label]) => ({ value, label }))}
            onChange={setNoteKind}
          />
          <textarea
            ref={composer}
            aria-label="New note"
            value={noteBody}
            onChange={(e) => setNoteBody(e.target.value)}
            rows={2}
            className="ui-input"
            placeholder="Question, assumption, decision, next step, notation, or handoff…"
          />
        </div>
        <div className="flex justify-end gap-2">
          <button
            type="button"
            className="ui-button"
            onClick={() => setComposing(false)}
          >
            Cancel
          </button>
          <button
            type="submit"
            className="ui-button ui-button--primary"
            disabled={!noteBody.trim()}
          >
            Save note
          </button>
        </div>
      </form>
      {!data.notes.length && (
        <EmptyState
          compact={compact}
          title="No notes yet."
          description="Notes record questions, assumptions, and decisions the assistant can use in this project."
        />
      )}
      {data.notes.length > 0 && !visibleNotes.length && (
        <EmptyState
          compact
          title={
            filter === "brief"
              ? "Pin saved notes to compose your brief."
              : "No matches."
          }
        />
      )}
      <div className={compact ? "overview-note-detail" : "space-y-2"}>
        {data.notes.map((note) => (
          <RetainedNote
            key={note.id}
            note={note}
            api={props}
            menu={noteMenu}
            condensed={compact && filter !== "brief"}
            selected={note.id === selectedId}
            visible={visibleNotes.includes(note)}
          />
        ))}
      </div>
      <ContextMenu menu={noteMenu} label="Note actions">
        {noteMenu.target && <NoteMenuItems actions={noteMenu.target} />}
      </ContextMenu>
    </section>
  );
}
