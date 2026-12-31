// The list behind Open a captured file… in a document's menu: the files saved
// with a document that was captured from a folder. A comparison can offer the
// files of both open copies, each under its name.
import { useState, type RefObject } from "react";
import type { CapturedFiles } from "../WorkspaceDocumentReader";
import {
  Button,
  EmptyState,
  Popover,
  SectionHeading,
  TextField,
} from "../../ui";

export interface CapturedSource extends CapturedFiles {
  /** Which open copy the files belong to: "Reading" or "Pinned". */
  label: string;
}

function Files({
  sources,
  named,
  onOpen,
}: {
  sources: CapturedSource[];
  named: boolean;
  onOpen: (source: CapturedSource, path: string) => void;
}) {
  const [filter, setFilter] = useState("");
  const query = filter.trim().toLowerCase();
  const found = sources
    .map((source) => ({
      source,
      paths: source.paths.filter((path) => path.toLowerCase().includes(query)),
    }))
    .filter(({ paths }) => paths.length > 0);
  return (
    <div className="space-y-3 p-3">
      <TextField
        type="search"
        label="Find a captured file"
        hideLabel
        placeholder="Find a file…"
        value={filter}
        onChange={(event) => setFilter(event.target.value)}
      />
      <div className="max-h-60 space-y-2 overflow-y-auto">
        {found.map(({ source, paths }) => (
          <section key={source.label}>
            {named && (
              <SectionHeading level={3} look="label">
                {source.label}
              </SectionHeading>
            )}
            {paths.map((path) => (
              <Button
                key={path}
                variant="quiet"
                size="sm"
                align="start"
                block
                className="font-normal text-ink"
                onClick={() => onOpen(source, path)}
              >
                <span className="truncate" title={path}>
                  {path}
                </span>
              </Button>
            ))}
          </section>
        ))}
        {!found.length && <EmptyState compact title="No matches." />}
      </div>
    </div>
  );
}

export default function DocumentCapturedFiles({
  open,
  onClose,
  anchorRef,
  ...files
}: {
  open: boolean;
  onClose: () => void;
  anchorRef: RefObject<HTMLElement | null>;
  sources: CapturedSource[];
  /** Name each copy, while two are open. */
  named: boolean;
}) {
  return (
    <Popover
      open={open && files.sources.length > 0}
      onClose={onClose}
      anchorRef={anchorRef}
      label="Open a captured file"
      align="end"
      width={440}
    >
      <Files
        {...files}
        onOpen={(source, path) => {
          anchorRef.current?.focus();
          onClose();
          source.open(path);
        }}
      />
    </Popover>
  );
}
