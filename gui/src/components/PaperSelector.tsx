import { useEffect, useRef, useState } from "react";
import { useReviewSetupEnvironment } from "./reviewSetupEnvironment";
import type {
  InputInterpretation,
  PrimaryInputSelection,
} from "../lib/workflowTypes";
import ReportIssueLink from "./ReportIssueLink";
import Button from "../ui/Button";
import { Icon } from "../ui/icons";
import { Menu, MenuItem } from "../ui/Menu";
import Tooltip from "../ui/Tooltip";

const DOCUMENT_EXTENSIONS = ["pdf", "tex", "docx", "pptx"];

const isDocumentPath = (path: string) => {
  const name = path.split(/[/\\]/).pop() ?? "";
  const dot = name.lastIndexOf(".");
  return (
    dot > 0 && DOCUMENT_EXTENSIONS.includes(name.slice(dot + 1).toLowerCase())
  );
};

interface Props {
  /** The selection the caller holds. When given, the selector is controlled
   *  and survives remounts; otherwise it keeps its own selection. */
  selection?: PrimaryInputSelection | null;
  onPathChange: (path: string | null) => void;
  onSelectionChange?: (selection: PrimaryInputSelection | null) => void;
  disabled: boolean;
  inputMode?: string;
}

export default function PaperSelector({
  selection: heldSelection,
  onPathChange,
  onSelectionChange,
  disabled,
  inputMode = "document",
}: Props) {
  const environment = useReviewSetupEnvironment();
  const openDialog = environment.chooseFiles;
  const isFolder = (path: string) =>
    environment.inputFiles(path).then(
      () => true,
      () => false,
    );
  const [ownSelection, setOwnSelection] =
    useState<PrimaryInputSelection | null>(null);
  const controlled = heldSelection !== undefined;
  const selection = controlled ? heldSelection : ownSelection;
  const setSelection = (next: PrimaryInputSelection | null) => {
    if (!controlled) setOwnSelection(next);
  };
  const [pickerError, setPickerError] = useState<string | null>(null);
  const [picking, setPicking] = useState(false);
  const [inputOptionsOpen, setInputOptionsOpen] = useState(false);
  const optionsRef = useRef<HTMLButtonElement>(null);
  const applySelection = (next: PrimaryInputSelection) => {
    setSelection(next);
    onPathChange(next.paths[0] ?? null);
    onSelectionChange?.(next);
  };

  const clearSelection = () => {
    setSelection(null);
    setPickerError(null);
    onPathChange(null);
    onSelectionChange?.(null);
  };

  const handleFile = async () => {
    setPickerError(null);
    setPicking(true);
    try {
      const path = await openDialog({
        multiple: true,
        filters: [
          { name: "Documents and slides", extensions: DOCUMENT_EXTENSIONS },
        ],
      });
      if (path) {
        const paths = (Array.isArray(path) ? path : [path]) as string[];
        const next: PrimaryInputSelection = {
          paths,
          interpretation: paths.length > 1 ? "batch" : "document",
          selectionKind: "file",
        };
        applySelection(next);
      }
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      setPickerError(`Couldn't open the file picker. ${message}`);
    } finally {
      setPicking(false);
    }
  };

  const handleDir = async () => {
    setPickerError(null);
    setPicking(true);
    try {
      const path = await openDialog({
        directory: true,
        multiple: false,
      });
      if (path) {
        const next: PrimaryInputSelection = {
          paths: [path as string],
          interpretation:
            inputMode === "folder" ? "source_tree" : "latex_project",
          selectionKind: "folder",
        };
        applySelection(next);
      }
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      setPickerError(`Couldn't open the folder picker. ${message}`);
    } finally {
      setPicking(false);
    }
  };

  const setInterpretation = (interpretation: InputInterpretation) => {
    if (!selection) return;
    const next = { ...selection, interpretation };
    setSelection(next);
    onSelectionChange?.(next);
  };

  const selectedPath = selection?.paths[0] ?? null;
  const selectedName = selectedPath?.split(/[/\\]/).pop();

  // The desktop shell reports dropped files with their real paths; the
  // browser's own drop event does not.
  const receiveDrop = async (paths: string[]) => {
    if (disabled || picking) return;
    setPickerError(null);
    if (inputMode === "folder") {
      const folder = paths.length === 1 ? paths[0] : null;
      if (!folder || !(await isFolder(folder))) {
        setPickerError("Drop one folder, or choose one.");
        return;
      }
      applySelection({
        paths: [folder],
        interpretation: "source_tree",
        selectionKind: "folder",
      });
      return;
    }
    const files = paths.filter(isDocumentPath);
    const skipped = paths.filter((path) => !isDocumentPath(path));
    if (files.length === 0) {
      setPickerError(
        `Only PDF, LaTeX, Word, and PowerPoint files can be dropped here. To use a folder, choose it with the folder button. Skipped: ${skipped.join(", ")}`,
      );
      return;
    }
    applySelection({
      paths: files,
      interpretation: files.length > 1 ? "batch" : "document",
      selectionKind: "file",
    });
    if (skipped.length)
      setPickerError(
        `Skipped ${skipped.length} unsupported ${skipped.length === 1 ? "file" : "files"}: ${skipped.join(", ")}`,
      );
  };
  const rootRef = useRef<HTMLDivElement>(null);
  const dropRef = useRef(receiveDrop);
  dropRef.current = receiveDrop;
  useEffect(() => {
    let disposed = false;
    let unsubscribe: (() => void) | null = null;
    void environment
      .onFileDrop((event) => {
        if (disposed || event.type !== "drop" || event.paths.length === 0)
          return;
        const root = rootRef.current;
        const hit = document.elementFromPoint?.(event.x, event.y);
        if (root && hit && root.contains(hit))
          void dropRef.current(event.paths);
      })
      .then((stop) => {
        if (disposed) stop();
        else unsubscribe = stop;
      });
    return () => {
      disposed = true;
      unsubscribe?.();
    };
  }, [environment]);

  return (
    <div ref={rootRef} className="review-input-picker">
      <div className="flex gap-2">
        {inputMode !== "folder" && (
          <Button
            onClick={handleFile}
            disabled={disabled || picking}
            align="start"
            className="review-file-button min-w-0 flex-1"
          >
            <span className="review-file-icon">
              <Icon name="file" className="h-5 w-5" />
            </span>
            <span className="min-w-0 truncate">
              {selection?.selectionKind === "file"
                ? selection.paths.length === 1
                  ? selectedName
                  : `${selection.paths.length} files selected`
                : "Choose files…"}
            </span>
            {selection?.selectionKind === "file" && (
              <span
                className="ml-auto shrink-0 text-ui-label font-normal text-ink-muted underline underline-offset-4"
                aria-hidden="true"
              >
                Change
              </span>
            )}
          </Button>
        )}
        {inputMode === "folder" ? (
          <button
            type="button"
            onClick={handleDir}
            disabled={disabled || picking}
            className="ui-button shrink-0 flex-1 justify-start"
          >
            <Icon name="folder-open" className="inline w-4 h-4" />
            <span className="ml-2">
              {selectedPath
                ? selectedPath.split(/[/\\]/).pop()
                : "Choose folder…"}
            </span>
          </button>
        ) : (
          <Tooltip label="Choose folder…">
            <button
              type="button"
              onClick={handleDir}
              disabled={disabled || picking}
              aria-label="Choose folder…"
              className="ui-button shrink-0"
            >
              <Icon name="folder-open" className="inline w-4 h-4" />
            </button>
          </Tooltip>
        )}
      </div>
      <p hidden={!!selectedPath} className="mt-2 text-ui-meta text-ink-muted">
        {inputMode === "folder"
          ? "Drop a folder here, or use the folder picker."
          : "Or drop files here · PDF, Word, PowerPoint, or LaTeX"}
      </p>
      {selectedPath && (
        <div className="review-selection-details mt-2 space-y-1.5">
          <div className="review-selected-path flex min-w-0 items-center gap-3 text-ui-meta">
            <p
              className="min-w-0 flex-1 truncate text-ink-muted"
              title={selection?.paths.join(", ") ?? selectedPath}
            >
              {selection?.paths.length === 1
                ? selectedPath
                : `${selection?.paths.length} documents · each gets its own review`}
            </p>
            {selection && selection.paths.length > 1 && (
              <details>
                <summary>Selected files</summary>
                <ul>
                  {selection.paths.map((path) => (
                    <li key={path} className="break-all">
                      {path}
                    </li>
                  ))}
                </ul>
              </details>
            )}
            <div className="flex gap-2 text-xs">
              <button
                type="button"
                onClick={
                  selection?.selectionKind === "folder" ? handleDir : handleFile
                }
                disabled={disabled || picking}
                className="ui-button ui-button--quiet ui-button--sm"
              >
                Replace
              </button>
              <button
                type="button"
                onClick={clearSelection}
                disabled={disabled}
                className="ui-button ui-button--quiet ui-button--sm"
              >
                Clear selection
              </button>
            </div>
          </div>
          {selection?.selectionKind === "folder" && (
            <div className="review-input-options">
              <button
                type="button"
                ref={optionsRef}
                disabled={disabled || picking}
                aria-label="Input options"
                aria-haspopup="menu"
                aria-expanded={inputOptionsOpen}
                onClick={() => setInputOptionsOpen(!inputOptionsOpen)}
              >
                {selection.interpretation === "latex_project"
                  ? "LaTeX project"
                  : selection.interpretation === "source_tree"
                    ? "Source folder"
                    : "Several documents"}
                <Icon name="chevron-down" className="h-3.5 w-3.5" />
              </button>
              <Menu
                open={inputOptionsOpen && !disabled && !picking}
                onClose={() => setInputOptionsOpen(false)}
                anchorRef={optionsRef}
                label="Input options"
              >
                {[
                  [
                    "latex_project",
                    "One LaTeX document",
                    "Finds the main TeX file and reads its local includes.",
                  ],
                  [
                    "source_tree",
                    "Browsable source folder",
                    "Reviewers can browse and read files in this folder.",
                  ],
                  [
                    "batch",
                    "Several documents",
                    "Each supported document directly inside the folder gets its own review.",
                  ],
                ].map(([mode, label, description]) => (
                  <MenuItem
                    key={mode}
                    description={description}
                    checked={selection.interpretation === mode}
                    onSelect={() =>
                      setInterpretation(mode as InputInterpretation)
                    }
                  >
                    {label}
                  </MenuItem>
                ))}
              </Menu>
            </div>
          )}
        </div>
      )}
      {pickerError && (
        <p role="alert" className="mt-1.5 text-xs text-danger">
          {pickerError}
          <ReportIssueLink />
        </p>
      )}
    </div>
  );
}
