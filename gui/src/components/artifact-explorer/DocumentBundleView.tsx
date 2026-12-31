import { useMemo, useState, type ReactNode } from "react";
import type {
  ArtifactEntry,
  PageArtifactIndex,
  DocumentBundle,
  DocumentNode,
} from "../../lib/artifactTypes";
import { CodeView } from "./ArtifactPreviews";
import Button from "../../ui/Button";
import EmptyState from "../../ui/EmptyState";
import { Fact, Facts } from "../../ui/Facts";
import Fold from "../../ui/Fold";
import SectionHeading from "../../ui/SectionHeading";
import Select from "../../ui/Select";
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

const Code = ({ children }: { children: ReactNode }) => (
  <span className="break-all font-mono text-ui-meta">{children}</span>
);

/** One extracted passage: its first lines, and all of it when opened. */
function Passage({
  node,
  children,
}: {
  node: DocumentNode;
  /** Buttons for the images it shows. */
  children: ReactNode;
}) {
  const kind = plainWords(node.kind);
  return (
    <Fold
      className="group [&.ui-fold>summary>svg]:mt-0.5 [&.ui-fold>summary]:items-start"
      title={
        <>
          {node.label || kind}
          {node.number && (
            <span className="ml-1 font-normal text-ink-muted">
              ({node.number})
            </span>
          )}
          <span className="ml-2 text-ui-meta font-normal text-ink-muted">
            {[node.label && kind, node.page && `Page ${node.page}`]
              .filter(Boolean)
              .join(" · ")}
          </span>
          {node.text && (
            <span className="mt-0.5 line-clamp-3 whitespace-pre-wrap text-ui-meta font-normal text-ink-muted group-open:hidden">
              {node.text.length > 800
                ? `${node.text.slice(0, 800)}…`
                : node.text}
            </span>
          )}
        </>
      }
    >
      {node.text && (
        <pre className="whitespace-pre-wrap font-sans text-ui-label leading-relaxed">
          {node.text}
        </pre>
      )}
      {children}
      <Fold title="Technical details">
        <Facts>
          <Fact label="Passage ID">
            <Code>{node.id}</Code>
          </Fact>
          {node.provenance?.method && (
            <Fact label="Read with">{node.provenance.method}</Fact>
          )}
          {node.representations?.map((representation, index) => (
            <Fact
              key={`${representation.format}-${index}`}
              label={<Code>{representation.format}</Code>}
            >
              <pre className="overflow-auto whitespace-pre-wrap text-ui-meta">
                {formatRepresentation(representation.content)}
              </pre>
            </Fact>
          ))}
        </Facts>
      </Fold>
    </Fold>
  );
}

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

  const imageLabel = (asset: { rel_path: string; label: string }) =>
    artifactsByPath.get(asset.rel_path)?.label.trim() || asset.label;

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
    <div className="space-y-6 p-5 text-ui-body text-ink">
      <section>
        <SectionHeading level={2}>Extracted document details</SectionHeading>
        <Facts layout="inline" className="mt-3">
          {summary.map(([label, value]) => (
            <Fact key={label} label={label}>
              <span className="font-medium tabular-nums">{value}</span>
            </Fact>
          ))}
        </Facts>
        <Fold title="Technical details" className="mt-3">
          <Facts>
            <Fact label="Format version">{bundle.schema_version}</Fact>
            <Fact label="Source">{plainWords(bundle.source_kind)}</Fact>
            <Fact label="Read with">
              {bundle.extraction?.method || "Not recorded"}
            </Fact>
            <Fact label="Document ID">
              <Code>{bundle.bundle_id}</Code>
            </Fact>
            {visualAssets.map((asset) => (
              <Fact key={asset.id} label={imageLabel(asset)}>
                <Code>{asset.rel_path}</Code>
                {asset.media_type && (
                  <span className="text-ink-muted"> · {asset.media_type}</span>
                )}
              </Fact>
            ))}
          </Facts>
        </Fold>
      </section>

      <section className="grid gap-6 lg:grid-cols-2">
        <div>
          <SectionHeading level={3}>Original sources</SectionHeading>
          <Facts className="mt-2">
            {(bundle.origins ?? []).map((origin) => (
              <Fact
                key={origin.id}
                label={[plainWords(origin.role), plainWords(origin.kind)]
                  .filter(Boolean)
                  .join(" · ")}
              >
                {origin.path}
              </Fact>
            ))}
          </Facts>
        </div>
        <div>
          <SectionHeading level={3}>Extraction quality</SectionHeading>
          {(bundle.quality ?? []).length === 0 ? (
            <EmptyState compact title="No extraction warnings recorded." />
          ) : (
            <ul className="mt-2 space-y-2">
              {bundle.quality.map((note, index) => (
                <li key={`${note.scope}-${index}`} className="text-ui-meta">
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
        <SectionHeading level={3}>Figures and images</SectionHeading>
        {visualAssets.length === 0 ? (
          <EmptyState compact title="No figures or images were extracted." />
        ) : (
          <div className="mt-2 grid gap-2 sm:grid-cols-2 xl:grid-cols-3">
            {visualAssets.map((asset) => {
              const indexedPage = indexedPageForPath(
                asset.rel_path,
                pageArtifacts,
              );
              const canOpen =
                artifactsByPath.has(asset.rel_path) || indexedPage !== null;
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
                  className="h-auto flex-col items-stretch gap-0 rounded-ui-md border-line p-3 font-normal transition-colors enabled:hover:border-line-strong disabled:opacity-60"
                >
                  <div className="flex justify-between gap-2">
                    <span className="truncate font-medium">
                      {imageLabel(asset)}
                    </span>
                    <span className="text-ui-meta text-ink-muted">
                      {plainWords(asset.kind)}
                    </span>
                  </div>
                  <div className="mt-1 text-ui-meta text-ink-muted">
                    {[
                      asset.page && `Page ${asset.page}`,
                      asset.width &&
                        asset.height &&
                        `${asset.width}×${asset.height}`,
                    ]
                      .filter(Boolean)
                      .join(" · ")}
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
        <SectionHeading
          level={3}
          action={
            <Select
              label="Show passages"
              size="sm"
              align="end"
              value={kindFilter}
              onChange={(kind) => {
                setKindFilter(kind);
                setNodeLimit(INITIAL_BUNDLE_NODES);
              }}
              options={filters.map((kind) => ({
                value: kind,
                label:
                  kind === "structure"
                    ? "Sections, math, tables and figures"
                    : kind === "all"
                      ? `All passages (${displayNodes.length})`
                      : `${plainWords(kind)} (${counts.get(kind) ?? 0})`,
              }))}
            />
          }
        >
          Extracted structure
        </SectionHeading>
        <p className="mt-1 text-ui-meta text-ink-muted">
          For the full text, open Extracted text.
        </p>
        <div className="mt-3">
          {visibleNodes.map((node) => (
            <Passage key={node.id} node={node}>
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
            </Passage>
          ))}
          {visibleNodes.length === 0 && (
            <EmptyState compact title="No matches." />
          )}
          {visibleNodes.length < matchingNodes.length && (
            <Button
              block
              className="mt-3"
              onClick={() =>
                setNodeLimit((limit) => limit + INITIAL_BUNDLE_NODES)
              }
            >
              Show more
            </Button>
          )}
        </div>
      </section>
    </div>
  );
}
