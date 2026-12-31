// The one notes list. The Notes page shows it in full; the Overview's project
// context shows it compact, with condensed rows and its own notes first. Both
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
import Fold from "../../ui/Fold";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";
import TextField from "../../ui/TextField";
import { keepsNativeMenu } from "../../lib/nativeContextMenu";
import { dateTimeLabel, relativeTime } from "../../lib/time";
import { useUnsavedText } from "../../lib/unsavedText";
import Notice from "../../ui/Notice";
import Select from "../../ui/Select";
import useRouteSnapshot from "../../hooks/useRouteSnapshot";
import { importedLabel } from "../research-panel/format";
import NoteMenuItems, { type NoteMenuActions } from "./NoteMenuItems";
import {
  NOTE_KINDS,
  muted,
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
const BRIEF_FILTER = { value: "brief", label: "In context" };

type NoteTarget = NoteMenuActions & { id: string };

function NoteCard({
  note,
  api,
  condensed = false,
  selected = false,
  menu,
  grouped,
}: {
  note: ResearchNote;
  api: SurfaceApi;
  condensed?: boolean;
  selected?: boolean;
  /** The list's right-click menu, opened with this note's actions. */
  menu: ContextMenuController<NoteTarget>;
  grouped: boolean;
}) {
  const { researchClient, projectClient, embeddedDialogs } =
    useProjectEnvironment();
  const { data, run, saveSettings } = api;
  const brief = data.settings.body.briefNoteIds;
  const excluded = data.settings.body.excludedNoteIds;
  const [editing, setEditing] = useState(false);
  const [open, setExpanded] = useState(selected);
  const expanded = !condensed || open;
  const editButton = useRef<HTMLButtonElement>(null);
  const finishEdit = () => {
    setEditing(false);
    requestAnimationFrame(() => {
      if (document.activeElement === document.body) editButton.current?.focus();
    });
  };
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
  // The sample project's notes are not the researcher's work.
  useUnsavedText("note", !embeddedDialogs && editing && body !== basis);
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
      finishEdit();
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
  const actions: NoteTarget = {
    id: note.id,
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
      className={`project-note ${selected && !condensed ? "ui-search-target" : ""}`}
      onContextMenu={menu.onContextMenu(actions)}
      onKeyDown={(event) => {
        if (!keepsNativeMenu(event.target, document.getSelection()))
          menu.onMenuKey(actions, event);
      }}
    >
      <div className="project-note-meta">
        <span className="font-medium text-ink">{noteKindLabel(note.kind)}</span>
        {(!grouped || !accepted) && (
          <span className={proposed ? "font-medium text-ink" : undefined}>
            · {noteStateLabel(note.state)}
          </span>
        )}
        {note.importedStatus && <span>· Imported</span>}
        {hidden && (
          <span className="font-medium text-ink">· Hidden from assistant</span>
        )}
        {inBrief && <span>· In project context</span>}
        {condensed ? (
          <Button
            className="ml-auto"
            size="sm"
            variant="quiet"
            aria-expanded={expanded}
            onClick={() => setExpanded(!expanded)}
          >
            {expanded ? "Close note" : "Open note"}
          </Button>
        ) : (
          <span className="ml-auto" title={dateTimeLabel(note.updatedAt)}>
            {relativeTime(note.updatedAt)}
          </span>
        )}
      </div>
      {note.importedStatus && (
        <p className="text-ui-meta text-warning">
          {importedLabel(note.importedStatus)}
        </p>
      )}
      {condensed && !expanded && (
        <p className="line-clamp-2 text-ui-label">{note.body.slice(0, 180)}</p>
      )}
      {opened.current && (
        <div hidden={!expanded}>
          <div className="project-note-line">
            {editing ? (
              <form
                className="min-w-0 flex-1 space-y-2"
                onSubmit={(event) => {
                  event.preventDefault();
                  void saveBody();
                }}
              >
                <TextField
                  label="Edit note"
                  multiline
                  rows={4}
                  disabled={saving}
                  value={body}
                  onChange={(event) => setBody(event.target.value)}
                  autoFocus
                />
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
                <div className="flex flex-wrap gap-2">
                  <Button
                    type="submit"
                    variant="primary"
                    size="sm"
                    disabled={saving || !body.trim()}
                  >
                    {saving ? "Saving…" : "Save changes"}
                  </Button>
                  <Button size="sm" disabled={saving} onClick={finishEdit}>
                    Cancel
                  </Button>
                </div>
              </form>
            ) : (
              <p className="project-note-body">{note.body}</p>
            )}
            <div className="project-note-actions">
              {actions.edit && (
                <Button
                  ref={editButton}
                  aria-label="Edit note"
                  variant="quiet"
                  size="sm"
                  onClick={actions.edit}
                >
                  Edit
                </Button>
              )}
              {proposed && (
                <>
                  <Button size="sm" onClick={actions.accept}>
                    Accept
                  </Button>
                  <Button size="sm" variant="quiet" onClick={actions.reject}>
                    Decline
                  </Button>
                </>
              )}
              {actions.restore && (
                <Button size="sm" onClick={actions.restore}>
                  Make current again
                </Button>
              )}
              {accepted && (
                <IconButton
                  size="sm"
                  label={`Note actions for ${note.body.slice(0, 80)}`}
                  tooltip="Note actions"
                  aria-haspopup="menu"
                  aria-expanded={menu.target?.id === note.id}
                  onClick={(event) => menu.open(actions, event.currentTarget)}
                >
                  <Icon name="more" />
                </IconButton>
              )}
            </div>
          </div>
          {earlier.length > 0 && (
            <Fold variant="quiet" title="Earlier wording" className="mt-2">
              {earlier.map((item, index) => (
                <div key={index} className={muted}>
                  <p>{dateTimeLabel(item.createdAt)}</p>
                  <p className="whitespace-pre-wrap text-ink">
                    {item.details.previous!.body}
                  </p>
                </div>
              ))}
            </Fold>
          )}
        </div>
      )}
    </div>
  );
}

/** Keeps a note mounted once shown, so an unsaved edit survives a filter. */
function RetainedNote({
  visible,
  heading,
  ...card
}: Parameters<typeof NoteCard>[0] & { visible: boolean; heading?: string }) {
  const visited = useRef(false);
  if (visible) visited.current = true;
  return visited.current ? (
    <div hidden={!visible}>
      {heading && <h3 className="project-note-group">{heading}</h3>}
      <NoteCard {...card} />
    </div>
  ) : null;
}

type NotesListProps = SurfaceApi & {
  /** The Overview's project context: condensed cards, its own notes first. */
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
  const { researchClient, embeddedDialogs } = useProjectEnvironment();
  const { data, workspaceId, run, compact = false } = props;
  const [noteBody, setNoteBody] = useState("");
  const [noteKind, setNoteKind] = useState<ResearchNote["kind"]>("question");
  const [composing, setComposing] = useState(false);
  // Closing the form, as Cancel does, puts the note aside.
  useUnsavedText(
    "new note",
    !embeddedDialogs && composing && noteBody.trim() !== "",
  );
  // Overview's Add → Note opens the Notes page's form with the cursor in it.
  const addButton = useRef<HTMLButtonElement>(null);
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
  const defaultFilter = compact ? "brief" : "current";
  const [filter, setFilter] = useState(defaultFilter);
  const [query, setQuery] = useState("");
  const notesRoot = useRef<HTMLElement>(null);
  const noteMenu = useContextMenu<NoteTarget>();
  const selectedId = props.selectedNoteId;
  const request = props.selectedNoteRequest;
  const found = data.notes.some((item) => item.id === selectedId);
  useEffect(() => {
    if (selectedId) {
      setFilter("all");
      setQuery("");
    }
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
  // Keep one keyed list when grouping saved notes and suggestions. A search
  // must not discard an edit when one of the headings disappears.
  const visibleIds = new Set(visibleNotes.map((item) => item.id));
  const suggested = visibleNotes.filter((item) => item.state === "proposed");
  const firstSaved = visibleNotes.find((item) => item.state === "accepted");
  const grouped = !compact && filter === "current";
  const ordered = grouped
    ? [...data.notes].sort(
        (a, b) =>
          Number(a.state === "proposed") - Number(b.state === "proposed"),
      )
    : data.notes;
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
      className="project-collection space-y-3"
      data-compact={compact || undefined}
    >
      {selectedId && !compact && !found && (
        <Notice tone="warning" role="status">
          The linked note isn’t in this project’s notes. It may still be loading
          or may have been removed.
        </Notice>
      )}
      <CollectionToolbar
        label="Notes"
        composing={composing}
        addRef={addButton}
        defaultFilter={defaultFilter}
        query={query}
        onQuery={setQuery}
        filter={filter}
        onFilter={setFilter}
        count={visibleNotes.length}
        filters={compact ? [BRIEF_FILTER, ...FILTERS] : FILTERS}
        onAdd={() => {
          setComposing(!composing);
          if (!composing) setFocusRequest((n) => n + 1);
        }}
      />
      <form
        hidden={!composing}
        className="space-y-2"
        onSubmit={(event) => {
          event.preventDefault();
          if (noteBody.trim()) add();
        }}
      >
        <div className="flex flex-wrap items-start gap-2">
          <Select
            label="Note type"
            value={noteKind}
            options={NOTE_KINDS.map(([value, label]) => ({ value, label }))}
            onChange={setNoteKind}
          />
          <TextField
            multiline
            hideLabel
            ref={composer}
            label="New note"
            value={noteBody}
            onChange={(e) => setNoteBody(e.target.value)}
            rows={2}
            className="min-w-0 flex-[1_1_16rem]"
            placeholder="Write a note…"
          />
        </div>
        <div className="flex justify-end gap-2">
          <Button
            onClick={() => {
              setComposing(false);
              addButton.current?.focus();
            }}
          >
            Cancel
          </Button>
          <Button type="submit" variant="primary" disabled={!noteBody.trim()}>
            Save note
          </Button>
        </div>
      </form>
      {!data.notes.length && (
        <EmptyState compact={compact} title="No notes yet." />
      )}
      {data.notes.length > 0 && !visibleNotes.length && (
        <EmptyState
          compact
          title={
            filter === "brief" && !query.trim()
              ? "No notes in the project context yet."
              : "No matches."
          }
        />
      )}
      <div className="project-note-list">
        {ordered.map((note) => (
          <RetainedNote
            key={note.id}
            note={note}
            api={props}
            menu={noteMenu}
            condensed={compact && filter !== "brief"}
            selected={note.id === selectedId}
            grouped={grouped}
            heading={
              grouped && note === firstSaved
                ? "Saved"
                : grouped && note === suggested[0]
                  ? `Suggestions · ${suggested.length}`
                  : undefined
            }
            visible={visibleIds.has(note.id)}
          />
        ))}
      </div>
      <ContextMenu menu={noteMenu} label="Note actions">
        {noteMenu.target && <NoteMenuItems actions={noteMenu.target} />}
      </ContextMenu>
    </section>
  );
}
