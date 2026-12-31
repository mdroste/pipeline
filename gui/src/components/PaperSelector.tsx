import { useState } from "react";
import { useReviewSetupEnvironment } from "./reviewSetupEnvironment";
import { useReviewDrop } from "./review-setup/useReviewDrop";
import type {
  InputInterpretation,
  PrimaryInputSelection,
} from "../lib/workflowTypes";
import Button from "../ui/Button";
import Fold from "../ui/Fold";
import { Icon } from "../ui/icons";
import IconButton from "../ui/IconButton";
import Notice from "../ui/Notice";
import Select from "../ui/Select";
import Tag from "../ui/Tag";
import Well from "../ui/Well";
import { plural } from "../lib/format";
import { workbenchErrorMessage } from "../lib/workbenchError";

const DOCUMENT_EXTENSIONS = ["pdf", "tex", "docx", "pptx"];

const isDocumentPath = (path: string) => {
  const name = path.split(/[/\\]/).pop() ?? "";
  const dot = name.lastIndexOf(".");
  return (
    dot > 0 && DOCUMENT_EXTENSIONS.includes(name.slice(dot + 1).toLowerCase())
  );
};

/** What a chosen folder holds, by the names Review details uses. */
const FOLDER_KINDS: {
  value: InputInterpretation;
  label: string;
  description: string;
}[] = [
  {
    value: "latex_project",
    label: "LaTeX project",
    description: "Finds the main TeX file and reads its local includes.",
  },
  {
    value: "source_tree",
    label: "Source folder",
    description: "Reviewers can browse and read files in this folder.",
  },
  {
    value: "batch",
    label: "Several documents",
    description:
      "Each supported document directly inside the folder gets its own review.",
  },
];

interface Props {
  /** The selection the caller holds. When given, the selector is controlled
   *  and survives remounts; otherwise it keeps its own selection. */
  selection?: PrimaryInputSelection | null;
  onPathChange: (path: string | null) => void;
  onSelectionChange?: (selection: PrimaryInputSelection | null) => void;
  disabled: boolean;
  inputMode?: string;
  /** How this review reads its PDFs, when that isn't the default. */
  pdfMethod?: string | null;
}

export default function PaperSelector({
  selection: heldSelection,
  onPathChange,
  onSelectionChange,
  disabled,
  inputMode = "document",
  pdfMethod,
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
      const message = workbenchErrorMessage(e);
      setPickerError(`Couldn’t open the file picker. ${message}`);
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
      const message = workbenchErrorMessage(e);
      setPickerError(`Couldn’t open the folder picker. ${message}`);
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
        `Skipped ${plural(skipped.length, "unsupported file")}: ${skipped.join(", ")}`,
      );
  };
  const { root, over } = useReviewDrop(receiveDrop, disabled || picking);

  const replace =
    selection?.selectionKind === "folder" ? handleDir : handleFile;
  const summary =
    selection && selection.paths.length > 1
      ? `${selection.paths.length} documents · each gets its own review`
      : selectedPath;
  return (
    <div
      ref={root}
      className="review-input-picker"
      data-drag-over={over || undefined}
    >
      {selectedPath ? (
        <div>
          <Well className="review-file-row">
            <Icon
              size="lg"
              name={selection?.selectionKind === "folder" ? "folder" : "file"}
              className="shrink-0 text-ink-muted"
            />
            <div className="review-file-name">
              <strong>
                {selection && selection.paths.length > 1
                  ? `${selection.paths.length} files selected`
                  : selectedName}
              </strong>
              <span title={selection?.paths.join(", ") ?? selectedPath}>
                {summary}
              </span>
            </div>
            {pdfMethod && <Tag>{pdfMethod}</Tag>}
            <Button
              size="sm"
              variant="quiet"
              onClick={replace}
              disabled={disabled || picking}
            >
              Replace
            </Button>
            <IconButton
              size="sm"
              label="Clear selection"
              onClick={clearSelection}
              disabled={disabled}
            >
              <Icon name="close" />
            </IconButton>
          </Well>
          {selection && selection.paths.length > 1 && (
            <Fold variant="quiet" title="Selected files" className="mt-2">
              <ul className="text-ui-meta text-ink-muted">
                {selection.paths.map((path) => (
                  <li key={path} className="break-all">
                    {path}
                  </li>
                ))}
              </ul>
            </Fold>
          )}
          {selection?.selectionKind === "folder" && (
            <div className="mt-2 flex justify-end">
              <Select
                size="sm"
                label="Folder contents"
                align="end"
                value={selection.interpretation}
                disabled={disabled || picking}
                options={FOLDER_KINDS}
                onChange={setInterpretation}
              />
            </div>
          )}
        </div>
      ) : (
        <Well className="review-drop">
          <Icon
            size="lg"
            name={inputMode === "folder" ? "folder" : "file"}
            className="shrink-0 text-ink-muted"
          />
          <div className="review-drop-copy">
            <strong>
              {inputMode === "folder"
                ? "Drop a folder here"
                : "Drop files here"}
            </strong>
            <span>
              {inputMode === "folder"
                ? "Reviewers can browse the files in it."
                : "PDF, Word, PowerPoint, or LaTeX"}
            </span>
          </div>
          <div className="review-drop-actions">
            {inputMode !== "folder" && (
              <Button
                size="sm"
                onClick={handleFile}
                disabled={disabled || picking}
              >
                Choose files…
              </Button>
            )}
            <Button
              size="sm"
              onClick={handleDir}
              disabled={disabled || picking}
            >
              Choose folder…
            </Button>
          </div>
        </Well>
      )}
      {pickerError && (
        <Notice
          variant="inline"
          tone="error"
          role="alert"
          className="mt-2 break-words"
        >
          {pickerError}
        </Notice>
      )}
    </div>
  );
}
