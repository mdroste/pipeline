import type { ContextItem } from "../../lib/deskClient";
import { BRIEF_PROMPT } from "../../lib/project-overview/documents";
import { currentManuscript } from "../../lib/project-overview/manuscript";
import Button from "../../ui/Button";
import type { SurfaceApi } from "./shared";
import NotesList from "./NotesList";

/** Project context is a view of the same editable notes, never a second record. */
export default function OverviewBrief(
  props: SurfaceApi & {
    onAsk: (prompt: string, context?: ContextItem[]) => void;
    selectedNoteId?: string;
    selectedNoteRequest?: number;
  },
) {
  const manuscript = currentManuscript(props.data).paper;
  return (
    <section className="overview-brief-content" aria-label="Project context">
      <NotesList {...props} compact />
      {!props.data.notes.length && manuscript?.revision && (
        <Button
          className="self-start"
          onClick={() =>
            props.onAsk(BRIEF_PROMPT, [
              {
                role: "main",
                object: {
                  kind: "paper",
                  id: manuscript.revision!.id,
                  revision: manuscript.revision!.contentHash,
                },
              },
            ])
          }
        >
          Draft from the paper
        </Button>
      )}
    </section>
  );
}
