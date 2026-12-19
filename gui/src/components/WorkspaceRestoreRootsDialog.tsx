import { displayPath } from "../lib/displayPath";
import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import Dialog from "../ui/Dialog";
import { Button, Notice } from "../ui";
import ReportIssueLink from "./ReportIssueLink";
import { workbenchErrorMessage } from "../lib/workbenchError";

export type RootMappings = Record<string, string | null>;

const ABSOLUTE_PATH = /^(\/|[A-Za-z]:[\\/]|\\\\)/;

/**
 * Ask where each project folder recorded in a research backup lives on this
 * computer. An empty field restores that project without a linked folder.
 */
export default function WorkspaceRestoreRootsDialog({
  roots,
  onDone,
}: {
  roots: string[];
  onDone: (mappings: RootMappings | null) => void;
}) {
  const [paths, setPaths] = useState(() => roots.map(() => ""));
  const [error, setError] = useState("");

  const setPath = (index: number, value: string) => {
    setError("");
    setPaths((current) =>
      current.map((path, i) => (i === index ? value : path)),
    );
  };

  const choose = async (index: number) => {
    try {
      const picked = await open({ directory: true, multiple: false });
      if (typeof picked === "string") setPath(index, picked);
    } catch (cause) {
      setError(
        `Couldn’t open the folder picker: ${workbenchErrorMessage(cause)}`,
      );
    }
  };

  const submit = () => {
    const trimmed = paths.map((path) => path.trim());
    if (trimmed.some((path) => path && !ABSOLUTE_PATH.test(path))) {
      setError(
        "Enter a full folder path, such as /Users/name/project, or leave the field empty.",
      );
      return;
    }
    onDone(
      Object.fromEntries(roots.map((root, i) => [root, trimmed[i] || null])),
    );
  };

  return (
    <Dialog
      open
      onClose={() => onDone(null)}
      title="Choose project folders"
      description="Choose each project’s folder on this computer. Leave a field blank to attach a folder later."
      onSubmit={(event) => {
        event.preventDefault();
        submit();
      }}
      bodyClassName="space-y-4"
      footer={
        <>
          <Button onClick={() => onDone(null)}>Cancel</Button>
          <Button type="submit" variant="primary">
            Restore
          </Button>
        </>
      }
    >
      {roots.map((root, index) => (
        <div key={root} className="space-y-1">
          <p className="break-all font-mono text-ui-meta text-ink-muted">
            {displayPath(root)}
          </p>
          <div className="flex gap-2">
            <input
              aria-label={`Folder on this computer for ${displayPath(root)}`}
              value={paths[index]}
              onChange={(event) => setPath(index, event.target.value)}
              placeholder="No linked folder"
              className="ui-input min-w-0 flex-1"
            />
            <Button
              aria-label={`Choose folder for ${displayPath(root)}`}
              onClick={() => void choose(index)}
              className="shrink-0"
            >
              Choose…
            </Button>
          </div>
        </div>
      ))}
      {error && (
        <Notice tone="error" role="alert">
          {error}
          <ReportIssueLink />
        </Notice>
      )}
    </Dialog>
  );
}
