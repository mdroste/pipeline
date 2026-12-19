// The assistants' map: what Pipeline read from the folder, as a short block
// for AGENTS.md, so other coding assistants start from the same page. Shown
// first; written only when the researcher presses Write, and only inside its
// marked block, so the file's own instructions stay as they are.

import { useEffect, useState } from "react";
import {
  AGENTS_FILE,
  BLOCK_START,
  agentsBlock,
  mergeAgents,
} from "../../../lib/project-map/agentsMap";
import { copyText } from "../../../lib/clipboard";
import {
  workspaceFileAdapter,
  type FilePreview,
} from "../../../lib/fileWorkspaceClient";
import type { ProjectMap } from "../../../lib/project-map/types";
import { studioClient } from "../../../lib/studioClient";
import { workbenchErrorMessage } from "../../../lib/workbenchError";
import { Icon } from "../../../ui/icons";
import Button from "../../../ui/Button";
import OverviewDialog from "../OverviewDialog";
import "./ProjectTools.css";

type Existing =
  | { state: "reading" }
  | { state: "absent" }
  | { state: "present"; file: FilePreview }
  | { state: "unreadable"; reason: string };

const base64 = (text: string) => {
  const bytes = new TextEncoder().encode(text);
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary);
};

export default function AssistantsMapDialog({
  workspaceId,
  map,
  open,
  onClose,
  onWritten,
}: {
  workspaceId: string;
  map: ProjectMap;
  open: boolean;
  onClose: () => void;
  onWritten: () => void;
}) {
  const [existing, setExisting] = useState<Existing>({ state: "reading" });
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [written, setWritten] = useState(false);
  const block = agentsBlock(map);

  useEffect(() => {
    if (!open) return;
    let live = true;
    setExisting({ state: "reading" });
    setWritten(false);
    setError(null);
    workspaceFileAdapter({ workspaceId }).readInline!(AGENTS_FILE)
      .then((file) => {
        if (!live) return;
        if (file.text === null || file.truncated || file.approximateText)
          setExisting({
            state: "unreadable",
            reason: `${AGENTS_FILE} couldn't be read whole as text, so Pipeline won't change it.`,
          });
        else setExisting({ state: "present", file });
      })
      .catch((cause) => {
        if (!live) return;
        // Only a missing file is created. Anything else, such as a link or a
        // file that can't be opened, is left alone and its reason shown.
        if ((cause as { code?: unknown } | null)?.code === "file_missing")
          setExisting({ state: "absent" });
        else
          setExisting({
            state: "unreadable",
            reason: `Couldn't read ${AGENTS_FILE}, so Pipeline won't change it. Use Copy instead to add the block yourself. ${workbenchErrorMessage(cause)}`,
          });
      });
    return () => {
      live = false;
    };
  }, [open, workspaceId]);

  const write = async () => {
    setBusy(true);
    setError(null);
    try {
      if (existing.state === "present")
        await studioClient.mutate(workspaceId, {
          action: "saveText",
          checkpointId: null,
          path: AGENTS_FILE,
          expectedHash: existing.file.hash,
          content: mergeAgents(existing.file.text, block),
        });
      else if (existing.state === "absent")
        await studioClient.mutate(workspaceId, {
          action: "createFile",
          checkpointId: null,
          path: AGENTS_FILE,
          base64: base64(mergeAgents(null, block)),
        });
      setWritten(true);
      onWritten();
    } catch (cause) {
      setError(
        `Couldn't write ${AGENTS_FILE}. ${workbenchErrorMessage(cause)}`,
      );
    } finally {
      setBusy(false);
    }
  };

  const where =
    existing.state === "present"
      ? existing.file.text?.includes(BLOCK_START)
        ? `Replaces Pipeline’s block in ${AGENTS_FILE}. The rest of the file stays as it is.`
        : `Adds the block at the end of ${AGENTS_FILE}. The rest of the file stays as it is.`
      : existing.state === "absent"
        ? `Creates ${AGENTS_FILE} in the project folder with only this block.`
        : existing.state === "unreadable"
          ? existing.reason
          : `Reading ${AGENTS_FILE}…`;
  return (
    <OverviewDialog
      title="Write a map for coding assistants"
      open={open}
      onClose={onClose}
      error={error}
      onDismissError={() => setError(null)}
      busy={busy}
    >
      <div className="assistants-map">
        <p>
          Claude Code, Codex and similar assistants read {AGENTS_FILE} before
          they work in a folder. This block tells them what Pipeline read: the
          paper, the code, and which script writes each table and figure.
        </p>
        <p className="assistants-map-where">{where}</p>
        <pre tabIndex={0}>{block}</pre>
        {written ? (
          <div className="flex items-center justify-end gap-2">
            <p role="status" className="mr-auto">
              Written to {AGENTS_FILE}.
            </p>
            <Button onClick={onClose}>Close</Button>
          </div>
        ) : (
          <div className="flex justify-end gap-2">
            <Button onClick={() => void copyText(block, "the block")}>
              <Icon name="copy" />
              Copy instead
            </Button>
            <Button
              variant="primary"
              disabled={
                busy ||
                existing.state === "reading" ||
                existing.state === "unreadable"
              }
              onClick={() => void write()}
            >
              Write to {AGENTS_FILE}
            </Button>
          </div>
        )}
      </div>
    </OverviewDialog>
  );
}
