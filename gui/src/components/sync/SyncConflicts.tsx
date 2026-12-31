import { useId, useState } from "react";
import {
  dropboxSyncClient,
  type SyncConflict,
  type SyncResolution,
  type SyncVersion,
} from "../../lib/dropboxSyncClient";
import { copyText } from "../../lib/clipboard";
import { plural } from "../../lib/format";
import { dateTimeLabel } from "../../lib/time";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import Fold from "../../ui/Fold";
import Notice from "../../ui/Notice";
import SectionHeading from "../../ui/SectionHeading";
import { deleteConversation } from "../conversationActions";
import { confirmDialog } from "../DialogService";
import RecordTable, { recordFields } from "./RecordTable";

/** A version's preview is its stored record, cut off after 2,000 characters.
 *  A cut one still gives the fields before the cut and the start of the text
 *  it falls in. */
function readPreview(preview: string): { value: unknown; complete: boolean } {
  const parse = (text: string) => {
    try {
      return { value: JSON.parse(text) as unknown };
    } catch {
      return null;
    }
  };
  const whole = parse(preview);
  if (whole) return { ...whole, complete: true };
  const cut =
    parse(`${preview.replace(/\\u?[0-9a-f]{0,3}$/i, "")}…"}`) ??
    parse(
      `${preview.slice(0, preview.lastIndexOf('\n  "')).replace(/,$/, "")}}`,
    );
  return { value: cut?.value, complete: false };
}

function VersionFields({
  value,
  complete,
}: {
  value: unknown;
  complete: boolean;
}) {
  const rows = [...recordFields(value)]
    .filter(([, text]) => text)
    .map(([name, text]) => ({ name, values: [text] }));
  if (rows.length) return <RecordTable columns={["Value"]} rows={rows} />;
  return (
    <p className="text-ink-muted">
      {complete
        ? "This version has no text to show."
        : "The preview is cut off. Open the full record to read it."}
    </p>
  );
}

export default function SyncConflicts({
  conflicts,
  count,
  deviceId,
  disabled,
  onResolve,
  onDeleted,
}: {
  conflicts: SyncConflict[];
  count: number;
  /** This computer, whose own version can be among those listed. */
  deviceId?: string;
  disabled: boolean;
  onResolve: (resolution: SyncResolution) => Promise<unknown>;
  /** A conversation was deleted here too, which a sync settles. */
  onDeleted: () => Promise<unknown>;
}) {
  const rowId = useId();
  const [records, setRecords] = useState<Record<string, unknown>>({});
  const [error, setError] = useState("");
  const attempt = async (work: () => Promise<unknown>) => {
    try {
      setError("");
      await work();
    } catch (cause) {
      setError(workbenchErrorMessage(cause));
    }
  };
  const resolve = async (conflict: SyncConflict, versionId: string | null) => {
    const confirmed = await confirmDialog(
      versionId
        ? "It replaces the version on this computer and on your other computers. Earlier versions stay in sync history."
        : "It replaces the versions on your other computers. Those versions stay in sync history.",
      versionId
        ? {
            title: `Use this version of “${conflict.title}”?`,
            confirmLabel: "Use this version",
          }
        : {
            title: `Keep this computer’s version of “${conflict.title}”?`,
            confirmLabel: "Keep mine",
          },
    );
    if (!confirmed) return;
    await attempt(() =>
      onResolve({
        kind: conflict.kind,
        entityId: conflict.entityId,
        expectedHeads: conflict.heads,
        versionId,
      }),
    );
  };
  const deleteHere = ({ entityId: id, title }: SyncConflict) =>
    attempt(async () => {
      if (await deleteConversation({ id, title })) await onDeleted();
    });
  const load = async (version: SyncVersion) => {
    const value = await dropboxSyncClient.version(version.id);
    setRecords((old) => ({ ...old, [version.id]: value }));
    return value;
  };
  if (!count) return null;
  const versionRow = (conflict: SyncConflict, version: SyncVersion) => {
    const nameId = `${rowId}-${version.id}`;
    const preview = readPreview(version.preview);
    const complete = version.id in records || preview.complete;
    const value = version.id in records ? records[version.id] : preview.value;
    const mine = version.deviceId === deviceId;
    return (
      <div
        key={version.id}
        className="space-y-2 border-t border-line pt-3 text-ui-label"
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <p id={nameId}>
            <span className="font-medium">
              {version.deviceName}
              {mine ? " (this computer)" : ""}
            </span>
            <span className="text-ink-muted">
              {" "}
              · {dateTimeLabel(version.createdAt)}
              {version.deleted ? " · Deleted on that computer" : ""}
            </span>
          </p>
          {!version.deleted && (
            <div className="flex flex-wrap gap-2">
              {!complete && (
                <Button
                  size="sm"
                  disabled={disabled}
                  aria-describedby={nameId}
                  onClick={() => void attempt(() => load(version))}
                >
                  Open full record
                </Button>
              )}
              <Button
                size="sm"
                disabled={disabled}
                aria-describedby={nameId}
                onClick={() =>
                  void attempt(async () =>
                    copyText(
                      JSON.stringify(
                        complete ? value : await load(version),
                        null,
                        2,
                      ),
                      "details",
                    ),
                  )
                }
              >
                Copy details
              </Button>
              <Button
                size="sm"
                disabled={disabled}
                aria-describedby={nameId}
                onClick={() => void resolve(conflict, version.id)}
              >
                {mine ? "Use this version" : "Use theirs"}
              </Button>
            </div>
          )}
        </div>
        {!version.deleted && (
          <VersionFields value={value} complete={complete} />
        )}
      </div>
    );
  };
  return (
    <section
      aria-label="Sync conflicts"
      className="space-y-3 border-t border-line pt-4"
    >
      <SectionHeading level={3} look="label">
        {plural(count, "sync conflict")}
      </SectionHeading>
      <p className="text-ui-label text-ink-muted">
        Both versions are kept. Review each record and choose what to use. Sync
        never permanently deletes research. To hide something on every computer,
        move the project to Trash or archive the conversation.
      </p>
      {error && (
        <Notice
          tone="error"
          role="alert"
          title="Couldn’t resolve the conflict."
        >
          <p>{error}</p>
        </Notice>
      )}
      <div>
        {conflicts.map((conflict) => (
          <Fold
            key={`${conflict.kind}:${conflict.entityId}`}
            title={conflict.title}
          >
            <div className="flex flex-wrap items-center justify-between gap-2 text-ui-label">
              <span className="font-medium">The version on this computer</span>
              <span className="flex flex-wrap gap-2">
                {conflict.kind === "sessions" &&
                  conflict.versions.every((version) => version.deleted) && (
                    <Button
                      size="sm"
                      disabled={disabled}
                      onClick={() => void deleteHere(conflict)}
                    >
                      Delete here too
                    </Button>
                  )}
                <Button
                  size="sm"
                  disabled={disabled}
                  onClick={() => void resolve(conflict, null)}
                >
                  Keep mine
                </Button>
              </span>
            </div>
            {conflict.versions.map((version) => versionRow(conflict, version))}
          </Fold>
        ))}
      </div>
      {count > conflicts.length && (
        <p className="text-ui-meta text-ink-muted">
          Showing the first {conflicts.length}. Resolve these, then sync to
          review the rest.
        </p>
      )}
    </section>
  );
}
