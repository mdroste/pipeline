/** Weekly review: what happened in each project over the last seven days,
 * from the store alone. With its weekly Automation set up, the section also
 * shows the review the assistant last wrote. */
import {
  digestClient,
  type DigestProject,
} from "../../lib/workbench/digestClient";
import { plural } from "../../lib/format";
import { taskClient } from "../../lib/taskClient";
import { dateTimeLabel, relativeTime } from "../../lib/time";
import { useSource } from "./data";
import { List, project, Row, type Props } from "./Rows";
import { limitOf } from "./layout";
import AssistantSetup from "./AssistantSetup";
import { answer } from "./assistant";

const summary = (p: DigestProject) =>
  [
    p.wordsAdded && plural(p.wordsAdded, "word"),
    p.notesAccepted && plural(p.notesAccepted, "note"),
    p.actionItemsCompleted &&
      plural(p.actionItemsCompleted, "action item done", "action items done"),
    p.conversations && plural(p.conversations, "conversation"),
    p.codeRuns &&
      plural(p.codeRuns, "run") +
        (p.failedRuns ? ` (${p.failedRuns} failed)` : ""),
  ]
    .filter(Boolean)
    .join(" · ");

export default function Weekly({
  tile,
  ids,
  projects,
  revision,
  autoRevision,
  setup,
}: Props & { setup: (session: string) => Promise<void> }) {
  const digest = useSource("digest", revision, () => digestClient.weekly(7));
  const written = useSource(
    "review:" + (tile.automation ?? ""),
    autoRevision,
    () =>
      tile.automation
        ? taskClient.result(tile.automation, "summary")
        : Promise.resolve(null),
  );
  const shown = (digest.data?.projects ?? []).filter(
    (p) => ids.includes("all") || ids.includes(p.projectId),
  );
  const text = answer(written.data?.output);
  const at = (written.data?.updatedAt ?? 0) * 1000;
  return (
    <>
      {text && (
        <div className="dash-review">
          <p>{text}</p>
          <span className="dash-meta" title={dateTimeLabel(at)}>
            Written {relativeTime(at)}
          </span>
        </div>
      )}
      <List
        pending={digest.pending}
        errors={digest.error ? [{ id: "digest", message: digest.error }] : []}
        projects={projects}
        limit={limitOf(tile)}
        empty="Nothing recorded this week."
        rows={shown.map((p) => (
          <Row
            key={p.projectId}
            title={p.project}
            meta={summary(p)}
            onClick={() => project(p.projectId, "overview")}
          />
        ))}
        more={
          !tile.automation && (
            <AssistantSetup
              label="Write a weekly review with the assistant"
              projectIds={[]}
              create={setup}
            />
          )
        }
      />
    </>
  );
}
