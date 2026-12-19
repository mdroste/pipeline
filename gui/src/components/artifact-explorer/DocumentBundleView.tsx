import { useMemo, useState } from "react";
import type {
  ArtifactEntry,
  PageArtifactIndex,
  DocumentBundle,
} from "../../lib/artifactTypes";
import { CodeView } from "./ArtifactPreviews";
import Button from "../../ui/Button";
import SegmentedControl from "../../ui/SegmentedControl";
import Tag, { type TagTone } from "../../ui/Tag";
import { indexedPageForPath, pageSelection } from "./navigation";
import {
  coalesceEquationNumberNodes,
  formatRepresentation,
  STRUCTURAL_KINDS,
  INITIAL_BUNDLE_NODES,
} from "./documentBundle";
/** "list_item" → "List item": an extraction enum in plain words. */
const plainWords = (value: string | null | undefined) => {
  const words = (value ?? "").replace(/[_-]+/g, " ").trim();
  return words ? words.charAt(0).toUpperCase() + words.slice(1) : "";
};

const QUALITY_TONES: Record<string, TagTone> = {
  error: "error",
  warning: "attention",
  warn: "attention",
};

export function DocumentBundleView({
  text,
  artifacts,
  pageArtifacts,
  onSelectArtifact,
}: {
  text: string;
  artifacts: ArtifactEntry[];
  pageArtifacts?: PageArtifactIndex | null;
  onSelectArtifact: (relPath: string) => void;
}) {
  const [kindFilter, setKindFilter] = useState("structure");
  const [nodeLimit, setNodeLimit] = useState(INITIAL_BUNDLE_NODES);
  const bundle = useMemo(() => {
    try {
      return JSON.parse(text) as DocumentBundle;
    } catch {
      return null;
    }
  }, [text]);
  const displayNodes = useMemo(
    () => coalesceEquationNumberNodes(bundle?.nodes ?? []),
    [bundle],
  );
  const counts = useMemo(() => {
    const result = new Map<string, number>();
    for (const node of displayNodes) {
      result.set(node.kind, (result.get(node.kind) ?? 0) + 1);
    }
    return result;
  }, [displayNodes]);
  const filters = useMemo(
    () => ["structure", "all", ...Array.from(counts.keys()).sort()],
    [counts],
  );
  const matchingNodes = useMemo(
    () =>
      displayNodes.filter((node) =>
        kindFilter === "structure"
          ? STRUCTURAL_KINDS.has(node.kind)
          : kindFilter === "all" || node.kind === kindFilter,
      ),
    [displayNodes, kindFilter],
  );
  const visibleNodes = matchingNodes.slice(0, nodeLimit);
  const artifactsByPath = useMemo(
    () => new Map(artifacts.map((artifact) => [artifact.rel_path, artifact])),
    [artifacts],
  );
  const assetById = useMemo(
    () => new Map((bundle?.assets ?? []).map((asset) => [asset.id, asset])),
    [bundle],
  );
  const visualAssets = useMemo(
    () => (bundle?.assets ?? []).filter((asset) => asset.kind !== "page"),
    [bundle],
  );

  if (!bundle) {
    return <CodeView text={text} relPath="document_bundle.json" />;
  }

  const summary = [
    ["Pages", bundle.pages?.length ?? 0],
    ["Passages", displayNodes.length],
    ["Figures", counts.get("figure") ?? 0],
    ["Tables", counts.get("table") ?? 0],
    ["Equations", counts.get("equation") ?? 0],
    ["Images", bundle.assets?.length ?? 0],
  ] as const;

  return (
    <div className="p-5 space-y-5 text-sm text-ink">
      <section>
        <h2 className="text-ui-title font-semibold">
          Extracted document details
        </h2>
        <dl className="mt-3 flex flex-wrap gap-x-6 gap-y-2">
          {summary.map(([label, value]) => (
            <div key={label} className="flex items-baseline gap-1.5">
              <dt className="text-ui-meta text-ink-muted">{label}</dt>
              <dd className="font-medium tabular-nums">{value}</dd>
            </div>
          ))}
        </dl>
        <details className="mt-3 text-ui-meta text-ink-muted">
          <summary className="cursor-pointer text-ui-label">
            Technical details
          </summary>
          <dl className="mt-2 grid grid-cols-[max-content_minmax(0,1fr)] gap-x-4 gap-y-1">
            <dt>Format version</dt>
            <dd>{bundle.schema_version}</dd>
            <dt>Source</dt>
            <dd>{plainWords(bundle.source_kind)}</dd>
            <dt>Read with</dt>
            <dd>{bundle.extraction?.method || "Not recorded"}</dd>
            <dt>Document ID</dt>
            <dd className="break-all font-mono">{bundle.bundle_id}</dd>
          </dl>
        </details>
      </section>

      <section className="grid gap-3 lg:grid-cols-2">
        <div className="rounded-lg border border-line p-3">
          <h3 className="ui-section-label">Original sources</h3>
          <div className="mt-2 space-y-2">
            {(bundle.origins ?? []).map((origin) => (
              <div key={origin.id}>
                <div className="font-medium">
                  {[plainWords(origin.role), plainWords(origin.kind)]
                    .filter(Boolean)
                    .join(" · ")}
                </div>
                <div className="mt-0.5 break-all font-mono text-ui-meta text-ink-muted">
                  {origin.path}
                </div>
              </div>
            ))}
          </div>
        </div>
        <div className="rounded-lg border border-line p-3">
          <h3 className="ui-section-label">Extraction quality</h3>
          {(bundle.quality ?? []).length === 0 ? (
            <p className="mt-2 text-xs text-ink-muted">
              No extraction warnings recorded.
            </p>
          ) : (
            <ul className="mt-2 space-y-2">
              {bundle.quality.map((note, index) => (
                <li key={`${note.scope}-${index}`} className="text-xs">
                  <Tag tone={QUALITY_TONES[note.severity] ?? "neutral"}>
                    {plainWords(note.severity)}
                  </Tag>{" "}
                  {note.scope && (
                    <span className="font-medium">
                      {plainWords(note.scope)}:
                    </span>
                  )}{" "}
                  {note.message}
                </li>
              ))}
            </ul>
          )}
        </div>
      </section>

      <section>
        <h3 className="text-sm font-semibold">Figures and images</h3>
        {visualAssets.length === 0 ? (
          <p className="mt-2 text-xs text-ink-muted">
            {bundle.pages?.length
              ? `${bundle.pages.length} page images are available in Pages. No separate figures or media files were extracted.`
              : "No figures or images were extracted."}
          </p>
        ) : (
          <div className="mt-2 grid gap-2 sm:grid-cols-2 xl:grid-cols-3">
            {visualAssets.map((asset) => {
              const indexedPage = indexedPageForPath(
                asset.rel_path,
                pageArtifacts,
              );
              const manifestArtifact = artifactsByPath.get(asset.rel_path);
              const displayLabel =
                manifestArtifact?.label.trim() || asset.label;
              const canOpen =
                manifestArtifact !== undefined || indexedPage !== null;
              return (
                <Button
                  key={asset.id}
                  align="start"
                  disabled={!canOpen}
                  onClick={() =>
                    onSelectArtifact(
                      indexedPage === null
                        ? asset.rel_path
                        : pageSelection(indexedPage),
                    )
                  }
                  className="h-auto flex-col items-stretch gap-0 rounded-lg border-line p-3 font-normal transition-colors enabled:hover:border-line-strong disabled:opacity-60"
                >
                  <div className="flex justify-between gap-2">
                    <span className="font-medium truncate">{displayLabel}</span>
                    <span className="text-ui-meta text-ink-muted">
                      {plainWords(asset.kind)}
                    </span>
                  </div>
                  <div className="mt-1 text-ui-meta text-ink-muted">
                    {asset.page ? `Page ${asset.page} · ` : ""}
                    {asset.width && asset.height
                      ? `${asset.width}×${asset.height} · `
                      : ""}
                    {asset.media_type}
                  </div>
                  <div className="mt-1 truncate font-mono text-ui-meta text-ink-muted">
                    {asset.rel_path}
                  </div>
                  {!canOpen && (
                    <div className="mt-1 text-ui-meta text-ink-muted">
                      This image wasn’t saved with the review.
                    </div>
                  )}
                </Button>
              );
            })}
          </div>
        )}
      </section>

      <section>
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h3 className="text-sm font-semibold">Extracted structure</h3>
          <SegmentedControl
            label="Passage filters"
            value={kindFilter}
            onChange={(kind) => {
              setKindFilter(kind);
              setNodeLimit(INITIAL_BUNDLE_NODES);
            }}
            options={filters.map((kind) => ({
              value: kind,
              label:
                kind === "structure"
                  ? "Structural"
                  : kind === "all"
                    ? `All (${displayNodes.length})`
                    : `${plainWords(kind)} (${counts.get(kind) ?? 0})`,
            }))}
          />
        </div>
        <p className="mt-1 text-xs text-ink-muted">
          For the full text, open Readable document.
        </p>
        <div className="mt-3 space-y-2">
          {visibleNodes.map((node) => (
            <details key={node.id} className="rounded-lg border border-line">
              <summary className="cursor-pointer list-none p-3">
                <div className="flex items-start justify-between gap-3">
                  <div>
                    <span className="font-medium">
                      {node.label || plainWords(node.kind)}
                    </span>
                    {node.number && (
                      <span className="ml-1 text-ink-muted">
                        ({node.number})
                      </span>
                    )}
                    <div className="mt-0.5 text-ui-meta text-ink-muted">
                      {node.id}
                      {node.page ? ` · page ${node.page}` : ""} ·{" "}
                      {node.provenance?.method}
                    </div>
                  </div>
                  <Tag>{plainWords(node.kind)}</Tag>
                </div>
                {node.text && (
                  <p className="mt-2 line-clamp-3 whitespace-pre-wrap text-xs text-ink-muted">
                    {node.text.length > 800
                      ? `${node.text.slice(0, 800)}…`
                      : node.text}
                  </p>
                )}
              </summary>
              <div className="border-t border-line p-3 space-y-3">
                {node.text && (
                  <pre className="whitespace-pre-wrap text-xs font-sans leading-relaxed">
                    {node.text}
                  </pre>
                )}
                {node.asset_ids?.length > 0 && (
                  <div className="flex flex-wrap gap-1">
                    {node.asset_ids.map((assetId) => {
                      const asset = assetById.get(assetId);
                      const indexedPage = asset
                        ? indexedPageForPath(asset.rel_path, pageArtifacts)
                        : null;
                      return (
                        <Button
                          key={assetId}
                          size="sm"
                          disabled={
                            !asset ||
                            (!artifactsByPath.has(asset.rel_path) &&
                              indexedPage === null)
                          }
                          onClick={() =>
                            asset &&
                            onSelectArtifact(
                              indexedPage === null
                                ? asset.rel_path
                                : pageSelection(indexedPage),
                            )
                          }
                        >
                          Open {asset?.label ?? assetId}
                        </Button>
                      );
                    })}
                  </div>
                )}
                {node.representations?.map((representation, index) => (
                  <details key={`${representation.format}-${index}`}>
                    <summary className="cursor-pointer text-ui-label font-medium text-ink-muted">
                      {representation.format} representation
                    </summary>
                    <pre className="mt-1 overflow-auto rounded bg-sunken p-2 text-ui-meta whitespace-pre-wrap">
                      {formatRepresentation(representation.content)}
                    </pre>
                  </details>
                ))}
              </div>
            </details>
          ))}
          {visibleNodes.length === 0 && (
            <p className="rounded border border-dashed border-line-strong p-4 text-xs text-ink-muted">
              No passages match this filter.
            </p>
          )}
          {visibleNodes.length < matchingNodes.length && (
            <Button
              block
              onClick={() =>
                setNodeLimit((limit) => limit + INITIAL_BUNDLE_NODES)
              }
            >
              Show{" "}
              {Math.min(
                INITIAL_BUNDLE_NODES,
                matchingNodes.length - visibleNodes.length,
              )}{" "}
              more ({matchingNodes.length - visibleNodes.length} remaining)
            </Button>
          )}
        </div>
      </section>
    </div>
  );
}
