/** Weekly review: what happened in each project over the last seven days,
 * from the store alone. With its weekly Automation set up, the section also
 * shows the review the assistant last wrote. */
import {
  digestClient,
  type DigestProject,
} from "../../lib/workbench/digestClient";
import { taskClient } from "../../lib/taskClient";
import { relativeTime } from "../../lib/time";
import { useSource } from "./data";
import { List, project, Row, type Props } from "./Rows";
import type { Tile } from "./layout";
import { limitOf } from "./layout";
import AssistantSetup from "./AssistantSetup";
import { answer, reviewChain, setUp, weekly } from "./assistant";

const count = (n: number, one: string, many = one + "s") =>
  n ? `${n.toLocaleString()} ${n === 1 ? one : many}` : "";
const summary = (p: DigestProject) =>
  [
    count(p.wordsAdded, "word"),
    count(p.notesAccepted, "note"),
    count(p.actionItemsCompleted, "action item done", "action items done"),
    count(p.conversations, "conversation"),
    count(p.codeRuns, "run") +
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
  change,
}: Props & { change: (patch: Partial<Tile>) => void }) {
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
  return (
    <>
      {text && (
        <div className="dash-review">
          <p>{text}</p>
          <span className="dash-meta">
            Written {relativeTime((written.data?.updatedAt ?? 0) * 1000)}
          </span>
        </div>
      )}
      <List
        pending={digest.pending}
        errors={digest.error ? [{ id: "digest", message: digest.error }] : []}
        projects={projects}
        limit={limitOf(tile)}
        empty="Nothing recorded in the last seven days."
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
              create={async (sessionId) =>
                change({
                  automation: await setUp(
                    reviewChain(),
                    sessionId,
                    weekly(4, 16),
                  ),
                })
              }
            />
          )
        }
      />
    </>
  );
}
