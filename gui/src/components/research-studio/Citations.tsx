import { useState } from "react";
import { open } from "@tauri-apps/plugin-shell";
import { appEvents } from "../../lib/appEvents";
import {
  projectIntegrations,
  type CitationIndex,
  type ZoteroPreview,
} from "../../lib/projectIntegrations";
import { doiUrl } from "../../lib/issues";
import ReportIssueLink from "../ReportIssueLink";
import { Button, Checkbox, Notice, TextField } from "../../ui";
import Select from "../../ui/Select";
import { useRevealOnError } from "./shared";
import { useStudioAction } from "./useStudioAction";

const count = (n: number) => `${n} ${n === 1 ? "reference" : "references"}`;

function ZoteroImport({
  workspaceId,
  checkpointId,
  bibliographies,
  disabled,
  onImported,
}: {
  workspaceId: string;
  checkpointId: string | null;
  /** The `.bib` files references can go to. */
  bibliographies: string[];
  disabled: boolean;
  onImported: (path: string) => void;
}) {
  const files = bibliographies.length ? bibliographies : ["references.bib"];
  const [chosen, setChosen] = useState("");
  const target = files.includes(chosen) ? chosen : files[0];
  const [preview, setPreview] = useState<ZoteroPreview | null>(null);
  const [selected, setSelected] = useState<string[]>([]);
  const [notice, setNotice] = useState("");
  const { run, busy, error } = useStudioAction();
  const errorRef = useRevealOnError(error);
  const load = (collection: string | null, start = 0) =>
    void run(async () => {
      setPreview(
        await projectIntegrations.zotero(
          collection,
          start,
          collection ? preview?.serverId : null,
        ),
      );
      setSelected([]);
      setNotice("");
    });
  return (
    <details>
      <summary>Import references from Zotero</summary>
      <p className="text-xs">
        Open Zotero and turn on “Allow other applications on this computer to
        communicate with Zotero” in its Advanced settings. References go at the
        end of the bibliography file, without their attachments.
      </p>
      <Button disabled={busy} onClick={() => load(null)}>
        Choose collection
      </Button>
      {error && (
        <Notice ref={errorRef} tone="error" role="alert">
          {error}
          <ReportIssueLink />
        </Notice>
      )}
      {preview && (
        <>
          <p className="text-xs">
            {preview.collection
              ? "Choose the references to import."
              : "Choose a collection."}
          </p>
          {preview.items
            .filter(
              (item) =>
                !["attachment", "note"].includes(item.data.itemType ?? ""),
            )
            .map((item) =>
              preview.collection ? (
                <Checkbox
                  key={item.key}
                  label={item.data.title || item.key}
                  checked={selected.includes(item.key)}
                  onChange={(checked) =>
                    setSelected((keys) =>
                      checked
                        ? [...keys, item.key]
                        : keys.filter((key) => key !== item.key),
                    )
                  }
                />
              ) : (
                <p key={item.key}>
                  <Button
                    variant="link"
                    disabled={busy}
                    onClick={() => load(item.key)}
                  >
                    {item.data.name || item.key}
                  </Button>
                </p>
              ),
            )}
          {preview.hasMore && (
            <Button
              disabled={busy}
              onClick={() =>
                load(preview.collection || null, preview.start + 100)
              }
            >
              Next 100 (clears selection)
            </Button>
          )}
          {preview.collection && (
            <div className="flex flex-wrap items-center gap-2">
              {files.length > 1 && (
                <Select
                  label="Add to"
                  value={target}
                  options={files.map((path) => ({ value: path, label: path }))}
                  onChange={setChosen}
                />
              )}
              <Button
                disabled={busy || disabled || !selected.length}
                onClick={() =>
                  void run(async () => {
                    const { added, present } =
                      await projectIntegrations.importZotero({
                        workspaceId,
                        checkpointId,
                        path: target,
                        serverId: preview.serverId,
                        items: selected,
                      });
                    setNotice(
                      [
                        added.length
                          ? `Added ${count(added.length)} to ${target}.`
                          : "",
                        present.length
                          ? `Already there: ${present.join(", ")}.`
                          : "",
                      ]
                        .filter(Boolean)
                        .join(" ") || "Zotero returned no references.",
                    );
                    setSelected([]);
                    if (added.length) onImported(target);
                  })
                }
              >
                Add selected to {target}
              </Button>
            </div>
          )}
        </>
      )}
      {notice && <p role="status">{notice}</p>}
    </details>
  );
}

export default function Citations({
  workspaceId,
  paths,
  sourcePath,
  sourceText,
  checkpointId,
  disabled,
  onInsert,
}: {
  workspaceId: string;
  paths: string[];
  sourcePath: string;
  sourceText: string;
  checkpointId: string | null;
  disabled: boolean;
  onInsert: (text: string) => void;
}) {
  const [bibliographies, setBibliographies] = useState(paths.join("\n"));
  const [index, setIndex] = useState<CitationIndex | null>(null);
  const [basis, setBasis] = useState<readonly (string | null)[] | null>(null);
  const [query, setQuery] = useState("");
  const { run, busy, error } = useStudioAction();
  const errorRef = useRevealOnError(error);
  // Compared item by item, so typing doesn't serialize the manuscript.
  const signature = [sourceText, sourcePath, checkpointId, bibliographies];
  const checkedThisText =
    basis !== null && basis.every((value, at) => value === signature[at]);
  const files = bibliographies
    .split("\n")
    .map((s) => s.trim())
    .filter(Boolean);
  const check = async (paths: string[], signed: readonly (string | null)[]) => {
    const result = await projectIntegrations.citations(workspaceId, {
      bibliographies: paths,
      sourcePath,
      sourceText,
      checkpointId,
    });
    setIndex(result);
    setBasis(signed);
  };
  const imported = (path: string) => {
    appEvents.emit("projects-changed", {});
    const listed = files.includes(path)
      ? bibliographies
      : [...files, path].join("\n");
    setBibliographies(listed);
    void run(() =>
      check(files.includes(path) ? files : [...files, path], [
        sourceText,
        sourcePath,
        checkpointId,
        listed,
      ]),
    );
  };
  const rows =
    index?.entries.filter((entry) =>
      `${entry.key} ${entry.title} ${entry.author} ${entry.year}`
        .toLowerCase()
        .includes(query.toLowerCase()),
    ) ?? [];
  return (
    <details className="border-b px-3 py-2 text-sm">
      <summary>Citations</summary>
      <div className="space-y-3 max-h-80 overflow-auto py-2">
        <TextField
          multiline
          label="Bibliography files (one project path per line)"
          rows={2}
          value={bibliographies}
          onChange={(event) => setBibliographies(event.target.value)}
          placeholder="references.bib"
        />
        <Button
          disabled={busy || !bibliographies.trim()}
          onClick={() => void run(() => check(files, signature))}
        >
          Index and check citations
        </Button>
        {error && (
          <Notice ref={errorRef} tone="error" role="alert">
            {error}
            <ReportIssueLink />
          </Notice>
        )}
        {index && (
          <>
            <p className="text-xs">
              {checkedThisText
                ? "Checked this editor text"
                : "Text or selection changed; check again"}
              . {index.coverage}
            </p>
            {index.missing.length > 0 ? (
              <p role="status">Missing keys: {index.missing.join(", ")}</p>
            ) : index.checked === "all" ? (
              <p>
                {index.citations.length
                  ? "No missing keys in the checked text."
                  : "No citations in the checked text."}
              </p>
            ) : (
              // The warnings say what was not read.
              index.checked === "some" && (
                <p>No missing keys among the citations that could be read.</p>
              )
            )}
            {index.warnings.map((warning) => (
              <p key={warning}>{warning}</p>
            ))}
            <TextField
              label="Search citations"
              hideLabel
              type="search"
              placeholder="Author, title, or key"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
            />
            {rows.slice(0, 100).map((entry, i) => (
              <article
                key={`${entry.path}/${entry.key}/${i}`}
                className="border-b py-2"
              >
                <p>
                  <strong>{entry.key}</strong> · {entry.title} · {entry.author}{" "}
                  {entry.year}
                </p>
                <Button
                  size="sm"
                  disabled={disabled || !/^[\w.:/+\-]+$/.test(entry.key)}
                  onClick={() =>
                    onInsert(
                      /\.(md|qmd|rmd)$/i.test(sourcePath)
                        ? `[@${entry.key}]`
                        : `\\cite{${entry.key}}`,
                    )
                  }
                >
                  Insert citation
                </Button>{" "}
                <Button
                  size="sm"
                  onClick={() =>
                    appEvents.emit("open-file", {
                      workspaceId,
                      location: { path: entry.path, line: entry.line },
                    })
                  }
                >
                  Open bibliography
                </Button>{" "}
                {entry.doi && (
                  <Button
                    size="sm"
                    onClick={() => void open(doiUrl(entry.doi!))}
                  >
                    Open DOI
                  </Button>
                )}
                {entry.url?.startsWith("https://") && (
                  <Button size="sm" onClick={() => void open(entry.url!)}>
                    Open source
                  </Button>
                )}
                {entry.warnings.map((warning) => (
                  <p className="text-xs" key={warning}>
                    {warning}
                  </p>
                ))}
              </article>
            ))}
            {query && rows.length === 0 && (
              <p className="text-xs text-ink-muted">No matches.</p>
            )}
            {rows.length > 100 && (
              <p>
                Showing 100 of {rows.length}. Narrow the search to see more.
              </p>
            )}
          </>
        )}
        <ZoteroImport
          workspaceId={workspaceId}
          checkpointId={checkpointId}
          bibliographies={files.filter((path) => /\.bib$/i.test(path))}
          disabled={disabled}
          onImported={imported}
        />
      </div>
    </details>
  );
}
