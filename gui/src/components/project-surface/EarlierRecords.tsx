import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  projectClient,
  type EarlierRecords as Summary,
  type EarlierRecordsExport,
} from "../../lib/projectClient";
import { couldnt } from "../../lib/workbenchError";
import { displayPath } from "../../lib/displayPath";
import { plural } from "../../lib/format";
import { Card, muted } from "./shared";
import Button from "../../ui/Button";

/**
 * Theory notes, experiments, claims and the other records whose views were
 * retired. Shown only to a project that has some, so they can be saved as
 * Markdown files. Nothing is deleted.
 */
export default function EarlierRecords({
  workspaceId,
  root,
  reportError,
  onChanged,
}: {
  workspaceId: string;
  root: string | null;
  reportError: (message: string) => void;
  /** Export can turn abandoned approaches into notes that other views list. */
  onChanged?: () => void;
}) {
  const [summary, setSummary] = useState<Summary | null>(null);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<EarlierRecordsExport | null>(null);
  useEffect(() => {
    let stale = false;
    setSummary(null);
    setDone(null);
    void Promise.resolve()
      .then(() => projectClient.earlierRecords(workspaceId))
      .then((next) => {
        if (!stale) setSummary(next);
      })
      // An unreadable summary only hides this card.
      .catch(() => undefined);
    return () => {
      stale = true;
    };
  }, [workspaceId]);
  if (!summary?.total) return null;
  const exportRecords = async () => {
    const destination = await open({
      directory: true,
      multiple: false,
      defaultPath: root ?? undefined,
      title: "Choose where to save the earlier records",
    });
    if (typeof destination !== "string") return;
    setBusy(true);
    try {
      const exported = await projectClient.exportEarlierRecords(
        workspaceId,
        destination,
      );
      setDone(exported);
      if (exported.notesCreated > 0) onChanged?.();
    } catch (cause) {
      reportError(couldnt("export the earlier records", cause));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Card
      title="Earlier records"
      action={
        <Button disabled={busy} onClick={() => void exportRecords()}>
          {busy ? "Exporting…" : "Export as Markdown…"}
        </Button>
      }
    >
      <p className={muted}>
        This project has {plural(summary.total, "record")} from views Pipeline
        no longer has. Export saves them as Markdown files in a new folder, one
        file per kind. The records stay in Pipeline either way.
      </p>
      <ul className="text-ui-meta">
        {summary.kinds.map((kind) => (
          <li key={kind.kind}>
            {kind.label} · {kind.count}
          </li>
        ))}
      </ul>
      {done && (
        <p role="status" className="text-ui-meta">
          Saved {plural(done.files.length, "file")} to{" "}
          <span className="break-all font-mono">
            {displayPath(done.directory)}
          </span>
          .
          {done.notesCreated > 0 &&
            ` ${done.notesCreated === 1 ? "1 abandoned approach is now a note." : `${done.notesCreated} abandoned approaches are now notes.`}`}
        </p>
      )}
    </Card>
  );
}
