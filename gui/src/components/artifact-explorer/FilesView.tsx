// Every file the review saved, for looking under the hood.
import { useMemo, useState } from "react";
import { artifactClient } from "../../lib/artifactClient";
import type { RunManifest } from "../../lib/artifactTypes";
import { SHOW_IN_FOLDER } from "../../lib/platform";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { Button, EmptyState, Notice, PaneToolbar } from "../../ui";
import { formatBytes } from "../../lib/format";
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
      <tr>
        <th
          colSpan={3}
          scope="rowgroup"
          className="px-5 pb-1 pt-4 text-left text-ui-meta font-medium text-ink-muted"
        >
          {section.label}
        </th>
      </tr>
      {files.map((file) => (
        <tr
          key={file.path}
          onClick={() => onSelect(file.path)}
          className="cursor-pointer border-b border-line hover:bg-hover"
        >
          <td className="max-w-0 truncate px-5 py-1.5" title={file.name}>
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
          <td
            className="max-w-0 truncate px-5 py-1.5 font-mono text-ui-meta text-ink-muted"
            title={file.path}
          >
            {file.path}
          </td>
          <td className="whitespace-nowrap px-5 py-1.5 text-right tabular-nums text-ink-muted">
            {formatBytes(file.bytes)}
          </td>
        </tr>
      ))}
      {(hidden > 0 || all) && (
        <tr>
          <td colSpan={3} className="px-3 py-1">
            <Button variant="quiet" size="sm" onClick={() => setAll(!all)}>
              {all ? "Show fewer" : `Show ${hidden} more`}
            </Button>
          </td>
        </tr>
      )}
    </tbody>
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
        <h2 className="text-ui-body font-semibold text-ink">Files</h2>
        <span className="flex-1" />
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
      <div className={first ? "min-h-0 flex-1 overflow-y-auto pb-6" : "hidden"}>
        <table className="w-full table-fixed border-collapse text-ui-label text-ink">
          <colgroup>
            <col className="w-[42%]" />
            <col />
            <col className="w-28" />
          </colgroup>
          <thead className="sticky top-0 bg-surface text-ui-meta text-ink-muted">
            <tr className="border-b border-line">
              <th className="px-5 py-2 text-left font-medium">Name</th>
              <th className="px-5 py-2 text-left font-medium">File</th>
              <th className="px-5 py-2 text-right font-medium">Size</th>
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
      </div>
    </div>
  );
}
