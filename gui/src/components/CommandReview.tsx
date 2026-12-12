import type { HostExecutionPreview } from "../lib/projectClient";
import { copyText } from "../lib/clipboard";

// Only compare with a preview we know was authorized in this window. The
// stored authorization is an opaque fingerprint, not a previous command.
const approved = new Map<string, HostExecutionPreview>();
export function rememberApproval(preview: HostExecutionPreview) {
  if (!preview?.authorized || !preview.profileId) return;
  approved.set(preview.profileId, preview);
  if (approved.size > 24) approved.delete(approved.keys().next().value!);
}

export default function CommandReview({
  preview,
  target,
  timeout,
}: {
  preview: HostExecutionPreview;
  target: string;
  timeout?: number;
}) {
  const previous = approved.get(preview.profileId);
  const fields = [
    ["command", "program or arguments"],
    ["cwd", "working folder"],
    ["inputs", "input manifest"],
    ["launch", "executable or environment"],
    ["outputs", "outputs"],
  ] as const;
  const changed = previous
    ? fields
        .filter(
          ([key]) =>
            JSON.stringify(previous[key]) !== JSON.stringify(preview[key]),
        )
        .map(([, name]) => name)
    : [];
  const files = Array.isArray(preview.inputs?.files)
    ? preview.inputs.files.flatMap((file) =>
        typeof file === "string"
          ? [file]
          : typeof file?.path === "string"
            ? [file.path]
            : [],
      )
    : [];
  const [program, ...args] = preview.command;
  const rows = [
    ["Program", program || "Unavailable"],
    ["Arguments", JSON.stringify(args)],
    ["Working folder", preview.cwd],
    ["Inputs", files.length ? files.join("\n") : "No file paths listed"],
    [
      "Expected outputs",
      preview.outputs?.length ? preview.outputs.join("\n") : "None listed",
    ],
  ];
  return (
    <section
      className="min-w-0 space-y-3 text-ui-label [overflow-wrap:anywhere]"
      aria-label="Command details"
    >
      <h3 className="font-semibold text-ink">{target}</h3>
      <dl className="divide-y divide-line">
        {rows.map(([label, value]) => (
          <div key={label} className="flex flex-wrap gap-x-2 py-2">
            <dt className="w-36 text-ink-muted">{label}</dt>
            <dd className="min-w-0 flex-1 basis-52 whitespace-pre-wrap font-mono text-ui-meta select-text">
              {value}
            </dd>
          </div>
        ))}
      </dl>
      <p>
        {preview.authorized
          ? "Approved for the current command and inputs."
          : previous
            ? changed.length
              ? "Changed since approval · " + changed.join(", ")
              : "Approval required. The prior command and listed inputs match. Other settings may have changed."
            : "Approval required. No previous approved preview is available in this window."}
      </p>
      {timeout != null && (
        <p>Pipeline stops this command after {timeout} seconds.</p>
      )}
      <p className="text-ui-meta text-ink-muted">{preview.boundary}</p>
      <button
        type="button"
        className="ui-button ui-button--link ui-button--sm"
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
      </button>
      <details>
        <summary className="cursor-pointer">
          Input manifest and launch details
        </summary>
        <pre className="max-h-56 overflow-auto select-text whitespace-pre-wrap py-2 text-ui-meta">
          {JSON.stringify(
            {
              inputs: preview.inputs,
              launch: preview.launch,
              fingerprint: preview.fingerprint,
            },
            null,
            2,
          )}
        </pre>
      </details>
    </section>
  );
}
