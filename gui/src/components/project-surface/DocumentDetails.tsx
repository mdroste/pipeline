// Document details, from the More menu or Choose source: a document's name,
// type and pin, and the working source file its Edit source opens. Saving
// details never creates a new document or version.
import { useId, useState } from "react";
import {
  documentType,
  documentTypes,
  type DocumentType,
} from "../../lib/documentTypes";
import type {
  PaperWithRevision,
  ResearchPaper,
} from "../../lib/workbench/researchTypes";
import Button from "../../ui/Button";
import Checkbox from "../../ui/Checkbox";
import Select from "../../ui/Select";
import TextField from "../../ui/TextField";

export default function DocumentDetails({
  focusSource,
  document,
  update,
  source,
  inferred,
  paths,
  onSource,
}: {
  focusSource: boolean;
  source: string;
  inferred: string | null;
  paths: string[];
  onSource?: (path: string) => Promise<void>;
  document: PaperWithRevision;
  update: (
    paper: ResearchPaper,
    patch: Partial<ResearchPaper>,
  ) => Promise<void>;
}) {
  const { paper } = document;
  const typeLabel = useId();
  const sourceList = useId();
  const [draftSource, setDraftSource] = useState(source);
  const [title, setTitle] = useState(paper.title);
  const [type, setType] = useState<DocumentType>(documentType(paper));
  const [pinned, setPinned] = useState(Boolean(paper.pinned));
  return (
    <div className="text-ui-label">
      <form
        className="mt-2 flex flex-wrap items-end gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          void update(paper, {
            title: title.trim(),
            documentType: type,
            pinned,
          });
        }}
      >
        <TextField
          label="Document name"
          maxLength={500}
          value={title}
          onChange={(e) => setTitle(e.target.value)}
        />
        <div className="space-y-1">
          <span id={typeLabel} className="ui-field-label">
            Document type
          </span>
          <Select
            labelledBy={typeLabel}
            value={type}
            onChange={setType}
            options={documentTypes.map((item) => ({
              value: item.id,
              label: item.label,
            }))}
          />
        </div>
        <Checkbox
          label="Pin"
          className="min-h-8"
          checked={pinned}
          onChange={setPinned}
        />
        <Button
          type="submit"
          disabled={
            !title.trim() ||
            (title.trim() === paper.title &&
              type === documentType(paper) &&
              pinned === Boolean(paper.pinned))
          }
        >
          Save details
        </Button>
      </form>
      {onSource && (
        <form
          className="mt-4 space-y-2 border-t border-line pt-3"
          onSubmit={(e) => {
            e.preventDefault();
            void onSource(draftSource.trim());
          }}
        >
          <TextField
            label="Working source"
            data-autofocus={focusSource || undefined}
            list={sourceList}
            placeholder={inferred ?? "Project-relative source path"}
            value={draftSource}
            onChange={(e) => setDraftSource(e.target.value)}
          />
          <datalist id={sourceList}>
            {paths
              .filter((path) =>
                /\.(tex|qmd|rmd|typ|md|py|r|jl|do|txt)$/i.test(path),
              )
              .map((path) => (
                <option key={path} value={path} />
              ))}
          </datalist>
          <Button type="submit" disabled={draftSource.trim() === source}>
            Save source
          </Button>
        </form>
      )}
    </div>
  );
}
