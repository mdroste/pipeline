// Every file the review saved, for looking under the hood.
import { useMemo, useState } from "react";
import { artifactClient } from "../../lib/artifactClient";
import type { RunManifest } from "../../lib/artifactTypes";
import { SHOW_IN_FOLDER } from "../../lib/platform";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { Button, EmptyState, Fold, Notice, PaneToolbar } from "../../ui";
import { formatBytes } from "../../lib/format";
import { SourceTitle } from "./SourceBars";
import { fileSections, type FileSection, type Reviewer } from "./sources";

const SECTION_LIMIT = 20;

function Section({
  section,
  onSelect,
}: {
  section: FileSection;
  onSelect: (path: string) => void;
}) {
  const [all, setAll] = useState(false);
  const files = all ? section.files : section.files.slice(0, SECTION_LIMIT);
  const hidden = section.files.length - files.length;
  return (
    <tbody>
      <tr className="hover:bg-transparent">
        <th
          colSpan={2}
          scope="rowgroup"
          className="pb-1 pt-4 text-ui-meta font-medium text-ink-muted"
        >
          {section.label}
        </th>
      </tr>
      {files.map((file) => (
        <tr
          key={file.path}
          onClick={() => onSelect(file.path)}
          className="cursor-pointer"
        >
          <td className="truncate" title={file.name}>
            <button
              type="button"
              className="max-w-full truncate text-left"
              onClick={(event) => {
                event.stopPropagation();
                onSelect(file.path);
              }}
            >
              {file.name}
            </button>
          </td>
          <td className="num text-ink-muted">{formatBytes(file.bytes)}</td>
        </tr>
      ))}
      {(hidden > 0 || all) && (
        <tr className="hover:bg-transparent">
          <td colSpan={2} className="px-1 py-1">
            <Button variant="quiet" size="sm" onClick={() => setAll(!all)}>
              {all ? "Show fewer" : `Show ${hidden} more`}
            </Button>
          </td>
        </tr>
      )}
    </tbody>
  );
}

/** Where each file sits in the review's folder. */
function FilePaths({ sections }: { sections: FileSection[] }) {
  const [open, setOpen] = useState(false);
  return (
    <Fold title="Technical details" className="mx-3 mt-6" onToggle={setOpen}>
      {open && (
        <table className="ui-table table-fixed">
          <thead>
            <tr>
              <th scope="col">Name</th>
              <th scope="col" className="w-3/5">
                Path in the review’s folder
              </th>
            </tr>
          </thead>
          <tbody>
            {sections.flatMap(({ files }) =>
              files.map(({ path, name }) => (
                <tr key={path}>
                  <td className="break-words">{name}</td>
                  <td className="break-all font-mono text-ui-meta text-ink-muted">
                    {path}
                  </td>
                </tr>
              )),
            )}
          </tbody>
        </table>
      )}
    </Fold>
  );
}

export default function FilesView({
  runId,
  manifest,
  reviewers,
  onSelect,
}: {
  runId: string;
  manifest: RunManifest;
  reviewers: Reviewer[];
  onSelect: (path: string) => void;
}) {
  const [error, setError] = useState("");
  const sections = useMemo(
    () => fileSections(manifest, reviewers),
    [manifest, reviewers],
  );
  const first = manifest.artifacts[0]?.rel_path;
  const report = manifest.artifacts.some((a) => a.rel_path === "report.md");
  const reveal = () => {
    setError("");
    artifactClient
      .reveal(runId, report ? "report.md" : first)
      .catch((cause) => setError(workbenchErrorMessage(cause)));
  };
  return (
    <div className="flex h-full min-h-0 flex-col">
      <PaneToolbar>
        <SourceTitle>Files</SourceTitle>
        {first && (
          <Button size="sm" onClick={reveal}>
            {SHOW_IN_FOLDER}
          </Button>
        )}
      </PaneToolbar>
      {error && (
        <Notice tone="error" role="alert" className="mx-4 mt-3 shrink-0">
          {error}
        </Notice>
      )}
      {!first && <EmptyState title="No saved files." />}
      <div
        className={
          first ? "min-h-0 flex-1 overflow-y-auto px-2 pb-6" : "hidden"
        }
      >
        <table className="ui-table ui-table--rows table-fixed">
          <thead className="sticky top-0 bg-surface">
            <tr>
              <th scope="col" className="pt-2">
                Name
              </th>
              <th scope="col" className="num w-28 pt-2">
                Size
              </th>
            </tr>
          </thead>
          {sections.map((section) => (
            <Section
              key={section.label}
              section={section}
              onSelect={onSelect}
            />
          ))}
        </table>
        <FilePaths sections={sections} />
      </div>
    </div>
  );
}
