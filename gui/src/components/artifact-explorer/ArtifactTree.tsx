import { Icon } from "../../ui/icons";
import Button from "../../ui/Button";
import IconButton from "../../ui/IconButton";
import Tooltip from "../../ui/Tooltip";
import { memo, useMemo, useState } from "react";
import type { ArtifactEntry, RunManifest } from "../../lib/artifactTypes";
import ResizeHandle from "../ResizeHandle";
import usePersistentPanelWidth from "../../hooks/usePersistentPanelWidth";
import { formatBytes } from "./format";
import { GROUPS, groupAgentReports, ungroupedArtifacts } from "./grouping";
import { PageBrowser } from "./PageNavigator";
const ArtifactList = memo(function ArtifactList({
  items,
  onSelect,
  selected,
}: {
  items: ArtifactEntry[];
  onSelect: (path: string) => void;
  selected: string;
}) {
  const [expanded, setExpanded] = useState(false);
  const visible = expanded ? items : items.slice(0, 10);

  return (
    <>
      <ul className="space-y-0.5">
        {visible.map((item) => (
          <li key={item.rel_path}>
            <button
              onClick={() => onSelect(item.rel_path)}
              title={`${item.rel_path} · ${formatBytes(item.bytes)}`}
              className={`w-full truncate rounded px-2 py-1 text-left text-ui-label transition-colors ${
                selected === item.rel_path
                  ? "ui-selected"
                  : "text-ink-muted hover:bg-sunken"
              }`}
            >
              {item.label}
            </button>
          </li>
        ))}
      </ul>
      {items.length > 10 && (
        <Button
          variant="quiet"
          size="sm"
          align="start"
          block
          onClick={() => setExpanded((value) => !value)}
          className="mt-1"
        >
          {expanded ? "Show fewer" : `Show ${items.length - 10} more`}
        </Button>
      )}
    </>
  );
});

const AgentReportList = memo(function AgentReportList({
  items,
  stepOutputs,
  onSelect,
  selected,
}: {
  items: ArtifactEntry[];
  stepOutputs: ArtifactEntry[];
  onSelect: (path: string) => void;
  selected: string;
}) {
  const groups = useMemo(
    () => groupAgentReports(items, stepOutputs),
    [items, stepOutputs],
  );

  return (
    <div className="space-y-2.5">
      {groups.map((group) => (
        <section key={group.key}>
          <h5
            className="mb-1 truncate px-2 text-ui-meta font-medium text-ink"
            title={group.label}
          >
            {group.label}
          </h5>
          <ArtifactList
            items={group.items}
            selected={selected}
            onSelect={onSelect}
          />
        </section>
      ))}
    </div>
  );
});

export default function ArtifactTree({
  navigationOpen,
  setNavigationOpen,
  manifest,
  artifactsByGroup,
  selected,
  selectArtifact,
}: {
  navigationOpen: boolean;
  setNavigationOpen: (open: boolean) => void;
  manifest: RunManifest;
  artifactsByGroup: Map<string, ArtifactEntry[]>;
  selected: string;
  selectArtifact: (path: string) => void;
}) {
  const [treeWidth, setTreeWidth] = usePersistentPanelWidth(
    "pipeline.ui.artifactTreeWidth",
    224,
    176,
    360,
  );
  const otherArtifacts = useMemo(
    () => ungroupedArtifacts(artifactsByGroup),
    [artifactsByGroup],
  );
  return (
    <>
      {navigationOpen ? (
        <nav
          style={{ width: treeWidth, maxWidth: "42vw" }}
          className="relative shrink-0 border-r border-line"
        >
          <div className="h-full space-y-4 overflow-y-auto p-3">
            <div className="flex items-center justify-between gap-2 px-1">
              <h3 className="ui-section-label">Saved outputs</h3>
              <IconButton
                size="sm"
                label="Hide file list"
                onClick={() => setNavigationOpen(false)}
              >
                <Icon name="chevron-left" className="h-3.5 w-3.5" />
              </IconButton>
            </div>
            {GROUPS.map((g) => {
              const items = artifactsByGroup.get(g.id) ?? [];
              const compactPages =
                g.id === "pages" ? manifest.page_artifacts : null;
              if (items.length === 0 && !compactPages?.count) return null;
              return (
                <div key={g.id}>
                  <h4 className="mb-1.5 ui-section-label">{g.label}</h4>
                  {g.description && (
                    <p className="mb-1.5 px-0.5 text-ui-meta leading-snug text-ink-muted">
                      {g.description}
                    </p>
                  )}
                  {g.id === "pages" ? (
                    <PageBrowser
                      items={items}
                      index={compactPages}
                      selected={selected}
                      onSelect={selectArtifact}
                    />
                  ) : g.id === "agent_response" ? (
                    <AgentReportList
                      items={items}
                      stepOutputs={artifactsByGroup.get("step") ?? []}
                      selected={selected}
                      onSelect={selectArtifact}
                    />
                  ) : (
                    <ArtifactList
                      items={items}
                      selected={selected}
                      onSelect={selectArtifact}
                    />
                  )}
                </div>
              );
            })}
            {otherArtifacts.length > 0 && (
              <div>
                <h4 className="mb-1.5 ui-section-label">Other files</h4>
                <ArtifactList
                  items={otherArtifacts}
                  selected={selected}
                  onSelect={selectArtifact}
                />
              </div>
            )}
          </div>
          <ResizeHandle
            currentWidth={treeWidth}
            defaultWidth={224}
            label="Resize file list"
            min={176}
            max={360}
            onResize={setTreeWidth}
          />
        </nav>
      ) : (
        <Tooltip label="Show file list" side="right">
          <button
            type="button"
            onClick={() => setNavigationOpen(true)}
            aria-label="Show file list"
            className="flex w-10 shrink-0 items-start justify-center border-r border-line pt-4 text-ink-muted
                       hover:bg-sunken hover:text-ink
                       focus-visible:-outline-offset-2"
          >
            <Icon name="folder" className="h-4 w-4" />
          </button>
        </Tooltip>
      )}
    </>
  );
}
