import type { HostExecutionPreview } from "../lib/projectClient";
import { copyText } from "../lib/clipboard";
import { Button, Fact, Facts, Fold } from "../ui";
import { commandLine } from "./research-panel/format";

/** The question over a command that waits for approval, wherever one is asked. */
export const RUN_COMMAND_TITLE = "Run this command?";

// Only compare with a preview we know was authorized in this window. The
// stored authorization is an opaque fingerprint, not a previous command.
const approved = new Map<string, HostExecutionPreview>();
export function rememberApproval(preview: HostExecutionPreview) {
  if (!preview?.authorized || !preview.profileId) return;
  approved.set(preview.profileId, preview);
  if (approved.size > 24) approved.delete(approved.keys().next().value!);
}

const FIELDS = [
  ["command", "program or arguments"],
  ["cwd", "working folder"],
  ["inputs", "input files"],
  ["launch", "program file or environment"],
  ["outputs", "expected outputs"],
] as const;

/** Whether this exact command may run, and what differs from the one approved. */
function approvalStatus(preview: HostExecutionPreview) {
  if (preview.authorized) return "Approved for the current command and inputs.";
  const previous = approved.get(preview.profileId);
  // An approval from before a restart can't be compared, so don't say there
  // never was one.
  if (!previous) return "Not approved in its current form.";
  const changed = FIELDS.filter(
    ([key]) => JSON.stringify(previous[key]) !== JSON.stringify(preview[key]),
  ).map(([, name]) => name);
  return `Changed since you last approved: ${changed.join(", ") || "other settings"}.`;
}

/** What an approval would run: the command as one line, the facts to check
 * before allowing it, and the full record behind Details. */
export default function CommandReview({
  preview,
  target,
  timeout,
}: {
  preview: HostExecutionPreview;
  target: string;
  timeout?: number;
}) {
  const files = Array.isArray(preview.inputs?.files)
    ? preview.inputs.files.flatMap((file) =>
        typeof file === "string"
          ? [file]
          : typeof file?.path === "string"
            ? [file.path]
            : [],
      )
    : [];
  return (
    <section
      className="min-w-0 space-y-2.5 text-ui-label [overflow-wrap:anywhere]"
      aria-label="Command details"
    >
      <h3 className="font-semibold text-ink">{target}</h3>
      {/* No height limit: nothing a researcher approves may sit out of view. */}
      <pre
        aria-label="Command"
        className="whitespace-pre-wrap rounded-ui-sm border border-line bg-sunken px-2.5 py-1.5 font-mono text-ui-meta leading-relaxed text-ink select-text"
      >
        {commandLine(preview.command) || "Unavailable"}
      </pre>
      <Facts className="select-text">
        <Fact label="Working folder">{preview.cwd}</Fact>
        <Fact label="Inputs">
          <span className="whitespace-pre-wrap">
            {files.length ? files.join("\n") : "No file paths listed"}
          </span>
        </Fact>
        <Fact label="Expected outputs">
          <span className="whitespace-pre-wrap">
            {preview.outputs?.length
              ? preview.outputs.join("\n")
              : "None listed"}
          </span>
        </Fact>
        {timeout != null && (
          <Fact label="Time limit">{`${timeout} seconds`}</Fact>
        )}
      </Facts>
      <p>{approvalStatus(preview)}</p>
      <p className="text-ui-meta text-ink-muted">{preview.boundary}</p>
      <Button
        variant="link"
        size="sm"
        onClick={() =>
          void copyText(
            JSON.stringify(
              { command: preview.command, cwd: preview.cwd },
              null,
              2,
            ),
            "command and folder",
          )
        }
      >
        Copy command and folder
      </Button>
      <Fold title="Details">
        <pre className="max-h-56 overflow-auto whitespace-pre-wrap text-ui-meta select-text">
          {JSON.stringify(
            {
              command: preview.command,
              inputs: preview.inputs,
              launch: preview.launch,
              fingerprint: preview.fingerprint,
            },
            null,
            2,
          )}
        </pre>
      </Fold>
    </section>
  );
}
