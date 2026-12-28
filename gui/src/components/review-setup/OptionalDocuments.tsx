// These paths belong to a single review draft. Only the desktop host reads
// the files and decides which paths are documents or folders.
import { useState } from "react";
import { inputSlotExtensions } from "../../lib/workflowPlaceholders";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";
import { useReviewSetupEnvironment } from "../reviewSetupEnvironment";
import { useReviewDrop } from "./useReviewDrop";

const LIMIT = 12;
const EXTENSIONS = [
  ...inputSlotExtensions(),
  "do",
  "ado",
  "mata",
  "r",
  "rmd",
  "qmd",
  "py",
  "jl",
  "m",
  "mod",
  "ipynb",
  "sql",
  "csv",
  "tsv",
  "json",
  "yaml",
  "yml",
  "bib",
  "typ",
];

/** The same names in the draft and in What will be sent. Show the path
 *  when two selections have the same name. */
export function AttachmentList({
  paths,
  disabled,
  remove,
}: {
  paths: string[];
  disabled?: boolean;
  remove?: (path: string) => void;
}) {
  const names = paths.map(
    (path) => path.split(/[/\\]/).filter(Boolean).pop() || path,
  );
  return (
    <ul aria-label="Attached files and folders" className="min-w-0">
      {paths.map((path, i) => {
        const name = names[i];
        const label =
          names.indexOf(name) === names.lastIndexOf(name) ? name : path;
        return (
          <li
            key={path}
            className="flex min-w-0 items-center gap-2 text-ui-label"
          >
            <Icon name="attach" size="sm" className="shrink-0 text-ink-muted" />
            <span className="min-w-0 flex-1 truncate" title={path}>
              {label}
            </span>
            {remove && (
              <IconButton
                size="sm"
                label={`Remove ${label}`}
                disabled={disabled}
                onClick={() => remove(path)}
              >
                <Icon name="close" size="sm" />
              </IconButton>
            )}
          </li>
        );
      })}
    </ul>
  );
}

export default function OptionalDocuments({
  paths,
  primary,
  batch,
  disabled,
  available,
  onChange,
}: {
  paths: string[];
  primary: string[];
  batch: boolean;
  disabled: boolean;
  available: boolean;
  onChange: (paths: string[]) => void;
}) {
  const environment = useReviewSetupEnvironment();
  const [picking, setPicking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const busy = disabled || picking;
  const add = (picked: string[]) => {
    const additions = [...new Set(picked)].filter(
      (path) => !paths.includes(path) && !primary.includes(path),
    );
    if (paths.length + additions.length > LIMIT) {
      setError(`Choose up to ${LIMIT} optional files and folders in total.`);
      return;
    }
    setError(
      additions.length < picked.length
        ? "Skipped files or folders already selected for review or attached here."
        : null,
    );
    if (additions.length) onChange([...paths, ...additions]);
  };
  const { root, over } = useReviewDrop(add, busy || !available);
  const choose = async (directory: boolean) => {
    setPicking(true);
    setError(null);
    try {
      const selection = await environment.chooseFiles({
        multiple: true,
        ...(directory
          ? { directory: true }
          : {
              filters: [
                { name: "Documents, code and data", extensions: EXTENSIONS },
              ],
            }),
      });
      if (selection && root.current)
        add(Array.isArray(selection) ? selection : [selection]);
    } catch (cause) {
      setError(`Couldn't open the picker. ${workbenchErrorMessage(cause)}`);
    } finally {
      setPicking(false);
    }
  };
  return (
    <div
      ref={root}
      className="review-attachments"
      data-drag-over={over || undefined}
    >
      <div className="review-design-row">
        <div className="review-design-copy">
          <h3>
            Optional documents
            {paths.length ? ` (${paths.length}/${LIMIT})` : ""}
          </h3>
          <p>
            {!available
              ? "No step in this workflow reads optional documents. Remove them or choose another workflow."
              : batch
                ? "Every review in this batch shares these files and folders."
                : "Drop references, data files or code folders here for context."}
          </p>
        </div>
        {available && (
          <div className="review-drop-actions">
            <Button
              size="sm"
              onClick={() => choose(false)}
              disabled={busy || paths.length >= LIMIT}
            >
              Add files…
            </Button>
            <Button
              size="sm"
              onClick={() => choose(true)}
              disabled={busy || paths.length >= LIMIT}
            >
              Add folders…
            </Button>
          </div>
        )}
      </div>
      {paths.length > 0 && (
        <>
          <AttachmentList
            paths={paths}
            disabled={busy}
            remove={(path) => {
              setError(null);
              onChange(paths.filter((other) => other !== path));
            }}
          />
          {available && (
            <p className="review-meta">
              By default, model steps that read the main document can consult
              these files. See Details for this workflow.
            </p>
          )}
        </>
      )}
      {error && (
        <p role="alert" className="text-ui-label text-danger">
          {error}
        </p>
      )}
    </div>
  );
}
