import CollectionToolbar from "./CollectionToolbar";
import { useProjectEnvironment } from "../../lib/projectEnvironment";
import { useEffect, useRef, useState } from "react";
import type { ResearchNote } from "../../lib/workbench/researchTypes";
import {
  ContextMenu,
  useContextMenu,
  type ContextMenuController,
} from "../../ui/ContextMenu";
import NoteMenuItems, { type NoteMenuActions } from "./NoteMenuItems";
import {
  NOTE_KINDS,
  button,
  input,
  muted,
  formatDate,
  noteKindLabel,
  op,
  type SurfaceApi,
} from "./shared";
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
  const [saving, setSaving] = useState(false);
  const saveBody = async () => {
    if (saving || !body.trim()) return;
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
  const update = (patch: { state?: "accepted" | "rejected" }) =>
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
  const hidden = excluded.includes(note.id);
  const setHidden = (checked: boolean) =>
    void saveSettings({
      excludedNoteIds: checked
        ? [...excluded, note.id]
        : excluded.filter((id) => id !== note.id),
    });
  const proposed = note.state === "proposed";
  const accepted = note.state === "accepted";
  const actions: NoteMenuActions = {
    edit: accepted && !editing ? startEdit : undefined,
    accept: proposed ? () => void update({ state: "accepted" }) : undefined,
    reject: proposed ? () => void update({ state: "rejected" }) : undefined,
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
      className="rounded-lg border border-gray-200 bg-white p-3 dark:border-neutral-800 dark:bg-neutral-950"
      onContextMenu={menu?.onContextMenu(actions)}
    >
      <div className={`flex flex-wrap items-center gap-x-2 ${muted}`}>
        <span className="font-medium">{noteKindLabel(note.kind)}</span>
        {note.state === "proposed" && (
          <span>
            {note.importedStatus ? "· Imported suggestion" : "· Suggested"}
          </span>
        )}
        {note.state === "rejected" && <span>· Rejected</span>}
        {note.state === "retired" && <span>· No longer current</span>}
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
                  className={`${input} mt-2`}
                  rows={4}
                  disabled={saving}
                  value={body}
                  onChange={(e) => setBody(e.target.value)}
                  autoFocus
                />
              </label>
              <div className="flex gap-2">
                <button className={button} disabled={saving || !body.trim()}>
                  {saving ? "Saving…" : "Save changes"}
                </button>
                <button
                  type="button"
                  className={button}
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
          {note.state === "proposed" && (
            <div className="flex gap-2">
              <button
                className={button}
                onClick={() => void update({ state: "accepted" })}
              >
                Accept
              </button>
              <button
                className={button}
                onClick={() => void update({ state: "rejected" })}
              >
                Reject
              </button>
            </div>
          )}
          {note.state === "accepted" && (
            <div className={`flex flex-wrap gap-4 ${muted}`}>
              {!editing && (
                <button
                  type="button"
                  className="underline underline-offset-2"
                  onClick={startEdit}
                >
                  Edit note
                </button>
              )}
              <label className="flex items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={inBrief}
                  onChange={(e) => setInBrief(e.target.checked)}
                />
                Pin in project brief
              </label>
              <label className="flex items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={hidden}
                  onChange={(e) => setHidden(e.target.checked)}
                />
                Hide from the assistant
              </label>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

function RetainedNote({
  note,
  api,
  visible,
  condensed = false,
  menu,
}: {
  note: ResearchNote;
  api: SurfaceApi;
  visible: boolean;
  condensed?: boolean;
  menu: ContextMenuController<NoteMenuActions>;
}) {
  const visited = useRef(false);
  if (visible) visited.current = true;
  return visited.current ? (
    <div hidden={!visible}>
      <NoteCard
        note={note}
        api={api}
        condensed={condensed}
        menu={menu}
        selected={
          (api as SurfaceApi & { selectedNoteId?: string }).selectedNoteId ===
          note.id
        }
      />
    </div>
  ) : null;
}

export default function ProjectNotes(
  props: SurfaceApi & {
    compact?: boolean;
    context?: boolean;
    selectedNoteId?: string;
    /** Bumped on every request to show a note, so the same note can be asked for again. */
    selectedNoteRequest?: number;
  },
) {
  const { researchClient } = useProjectEnvironment();
  const { data, workspaceId, run } = props;
  const [noteBody, setNoteBody] = useState("");
  const [noteKind, setNoteKind] = useState<ResearchNote["kind"]>("question");
  const [selected, setSelected] = useState("");
  const [composing, setComposing] = useState(false);
  const [filter, setFilter] = useState(props.context ? "brief" : "current");
  const [query, setQuery] = useState("");
  const notesRoot = useRef<HTMLElement>(null);
  const noteMenu = useContextMenu<NoteMenuActions>();
  useEffect(() => {
    if (props.selectedNoteId) {
      setSelected(props.selectedNoteId);
      setFilter("all");
    }
  }, [props.selectedNoteId, props.selectedNoteRequest]);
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
  const note = data.notes.find((item) => item.id === selected) ?? data.notes[0];
  useEffect(() => {
    if (!props.selectedNoteId || filter !== "all") return;
    const target = Array.from(
      notesRoot.current?.querySelectorAll<HTMLElement>("[data-note-id]") ?? [],
    ).find((element) => element.dataset.noteId === props.selectedNoteId);
    target?.scrollIntoView?.({ block: "nearest" });
  }, [props.selectedNoteId, props.selectedNoteRequest, filter]);
  return (
    <section
      ref={notesRoot}
      className={`space-y-3 ${props.compact ? "overview-notes" : ""}`}
    >
      {!props.compact && <h2 className="font-semibold">Notes</h2>}
      {(!props.compact || props.context) && (
        <CollectionToolbar
          label="Notes"
          query={query}
          onQuery={setQuery}
          filter={filter}
          onFilter={setFilter}
          count={visibleNotes.length}
          filters={[
            ...(props.context ? [{ value: "brief", label: "Brief" }] : []),
            { value: "current", label: "Current" },
            { value: "all", label: "All notes" },
            { value: "suggested", label: "Suggested" },
            { value: "rejected", label: "Rejected" },
            { value: "retired", label: "Retired" },
          ]}
          onAdd={() => setComposing(!composing)}
        />
      )}
      {props.compact && !props.context && (
        <div className="overview-actions">
          {!!data.notes.length && (
            <label className="overview-note-picker">
              Saved note
              <select
                className="ui-input"
                aria-label="Saved note"
                value={note?.id ?? ""}
                onChange={(event) => setSelected(event.target.value)}
              >
                {data.notes.map((item) => (
                  <option key={item.id} value={item.id}>
                    {noteKindLabel(item.kind)} · {item.state} ·{" "}
                    {item.body.slice(0, 80)}
                  </option>
                ))}
              </select>
            </label>
          )}
          <button
            type="button"
            className="ui-button"
            aria-expanded={composing}
            onClick={() => setComposing(!composing)}
          >
            {composing ? "Close new note" : "Add a note"}
          </button>
        </div>
      )}
      <div hidden={!composing} className="flex flex-wrap gap-2 sm:flex-nowrap">
        <select
          aria-label="Note type"
          className="rounded-md border border-gray-300 bg-transparent px-2 text-ui-label dark:border-neutral-700"
          value={noteKind}
          onChange={(e) => setNoteKind(e.target.value as ResearchNote["kind"])}
        >
          {NOTE_KINDS.map(([value, label]) => (
            <option key={value} value={value}>
              {label}
            </option>
          ))}
        </select>
        <textarea
          aria-label="New note"
          value={noteBody}
          onChange={(e) => setNoteBody(e.target.value)}
          rows={2}
          className={input}
          placeholder="Write a note…"
        />
        <button
          className={button}
          disabled={!noteBody.trim()}
          onClick={() =>
            void run(async () => {
              await researchClient.createNote({
                workspaceId,
                paperId: null,
                kind: noteKind,
                body: noteBody,
                state: "accepted",
                origin: "user",
                pinned: Boolean(props.context && filter === "brief"),
                operationId: op(),
              });
              setNoteBody("");
              setComposing(false);
            })
          }
        >
          Save note
        </button>
      </div>
      {!data.notes.length && <p className={muted}>No notes yet.</p>}
      {data.notes.length > 0 && !visibleNotes.length && (
        <p className={muted}>
          {filter === "brief"
            ? "Pin accepted notes to compose your brief."
            : "No matching notes."}
        </p>
      )}
      <div className={props.compact ? "overview-note-detail" : "space-y-2"}>
        {data.notes.map((n) =>
          props.compact ? (
            <RetainedNote
              key={n.id}
              note={n}
              api={props}
              menu={noteMenu}
              condensed={filter !== "brief"}
              visible={
                props.context ? visibleNotes.includes(n) : n.id === note?.id
              }
            />
          ) : (
            <RetainedNote
              key={n.id}
              note={n}
              api={props}
              menu={noteMenu}
              visible={visibleNotes.includes(n)}
              condensed
            />
          ),
        )}
      </div>
      <ContextMenu menu={noteMenu} label="Note actions">
        {noteMenu.target && <NoteMenuItems actions={noteMenu.target} />}
      </ContextMenu>
      {data.noteHistory?.length ? (
        <details
          className={`rounded-md border border-gray-200 p-3 dark:border-neutral-800 ${muted}`}
        >
          <summary className="cursor-pointer">
            Earlier wording of edited notes
          </summary>
          {data.noteHistory.map((item, index) => (
            <div key={`${item.noteId}-${index}`} className="mt-3">
              <p>{formatDate(item.createdAt)}</p>
              {item.details.previous ? (
                <p className="whitespace-pre-wrap text-gray-700 dark:text-neutral-300">
                  {item.details.previous.body}
                </p>
              ) : (
                <p>
                  Only the note’s settings changed; the earlier text was not
                  kept.
                </p>
              )}
            </div>
          ))}
        </details>
      ) : null}
    </section>
  );
}
