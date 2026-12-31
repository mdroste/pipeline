/** Quick capture: file a note or an action item in a project without
 * leaving the Dashboard. Notes are the researcher's own, accepted and with
 * origin "user", never proposals; action items use the project's createTask.
 * Every note belongs to a project, so a capture needs one. Text waiting to be
 * added outlives the section, which other views and Customize take away. */
import { useSyncExternalStore, useState } from "react";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import SegmentedControl from "../../ui/SegmentedControl";
import Select from "../../ui/Select";
import TextField from "../../ui/TextField";
import { appEvents } from "../../lib/appEvents";
import { projectClient } from "../../lib/projectClient";
import { researchClient } from "../../lib/workbench/researchClient";
import type { ResearchNote } from "../../lib/workbench/researchTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import type { Props } from "./Rows";

type Kind =
  "task" | Extract<ResearchNote["kind"], "next_step" | "question" | "decision">;
const kinds: { value: Kind; label: string }[] = [
  { value: "next_step", label: "Next step" },
  { value: "question", label: "Question" },
  { value: "decision", label: "Decision" },
  { value: "task", label: "Action item" },
];
const operation = () => `project-${crypto.randomUUID()}`;
/** Unfiled text by section, until it is added or Pipeline quits. */
type Draft = { text: string; busy: boolean };
const empty: Draft = { text: "", busy: false };
const waiting = new Map<string, Draft>();
const listeners = new Set<() => void>();
function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
function write(id: string, draft: Draft) {
  if (draft.text || draft.busy) waiting.set(id, draft);
  else waiting.delete(id);
  for (const listener of listeners) listener();
}

export default function Capture({ tile, projects, refresh }: Props) {
  const draft = useSyncExternalStore(
    subscribe,
    () => waiting.get(tile.id) ?? empty,
  );
  const { text, busy } = draft;
  const [kind, setKind] = useState<Kind>("next_step");
  const [chosen, choose] = useState("");
  const [error, setError] = useState("");
  const [done, setDone] = useState("");
  const target =
    projects.length === 1 ? projects[0] : projects.find((p) => p.id === chosen);
  async function save() {
    const body = text.trim();
    if (busy || !body || !target) return;
    write(tile.id, { ...draft, busy: true });
    setError("");
    let saved = false;
    try {
      if (kind === "task") {
        await projectClient.mutate(target.id, {
          action: "createTask",
          objective: body,
          anchorId: null,
          expectedOutputs: [],
          expectedChecks: [],
        });
        appEvents.emit("projects-changed", {});
      } else {
        await researchClient.createNote({
          workspaceId: target.id,
          paperId: null,
          kind,
          body,
          state: "accepted",
          origin: "user",
          pinned: false,
          operationId: operation(),
        });
        appEvents.emit("project-notes-changed", { workspaceId: target.id });
      }
      saved = true;
      setDone("Added to " + target.name);
      refresh();
    } catch (e) {
      setError(workbenchErrorMessage(e));
    } finally {
      const latest = waiting.get(tile.id);
      // What was typed after the saved words stays, without them, so adding
      // it does not file them twice.
      if (latest)
        write(tile.id, {
          busy: false,
          text:
            saved && latest.text.startsWith(draft.text)
              ? latest.text.slice(draft.text.length).trimStart()
              : latest.text,
        });
    }
  }
  return (
    <form
      className="dash-capture"
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      <TextField
        multiline
        rows={2}
        label="Capture"
        hideLabel
        placeholder="Write it down"
        value={text}
        onChange={(e) => {
          write(tile.id, { text: e.target.value, busy });
          setDone("");
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
            e.preventDefault();
            void save();
          }
        }}
      />
      <div className="dash-tools">
        <SegmentedControl
          label="Capture as"
          value={kind}
          options={kinds}
          onChange={setKind}
        />
        {projects.length > 1 && (
          <Select
            size="sm"
            className="max-w-64"
            label="Capture project"
            placeholder="Project"
            value={target?.id ?? ""}
            options={projects.map((p) => ({ value: p.id, label: p.name }))}
            onChange={choose}
          />
        )}
        <Button
          size="sm"
          variant="primary"
          type="submit"
          disabled={busy || !text.trim() || !target}
        >
          Add
        </Button>
      </div>
      <span className="dash-meta" role="status">
        {done}
      </span>
      {error && (
        <Notice tone="error" variant="inline" role="alert">
          {error}
        </Notice>
      )}
    </form>
  );
}
