// Workflow overview: a numbered rail of the stages a review runs through.
//
// Stage 1 prepares the input (extract + orient). Each later number is one
// dependency-ready execution wave, the same numbering the run-progress view
// uses. Review steps are cards; system work (preparation, merge) stays quiet.
// Clicking any node selects that stage in the editor.

import {
  useId,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
} from "react";
import { ContextMenu, useContextMenu } from "../ui/ContextMenu";
import Button from "../ui/Button";
import Tag from "../ui/Tag";
import Tooltip from "../ui/Tooltip";
import { Icon } from "../ui/icons";
import type { AdaptiveAgentRange } from "../lib/autoReview";
import type { MergeConfig, StepConfig } from "../lib/workflowTypes";
import {
  agentName,
  buildOverview,
  type OverviewModel,
  type OverviewNode,
  type OverviewStage,
  type WaveSelection,
} from "../lib/workflowOverview";
import { plural } from "../lib/format";

export type { WaveSelection } from "../lib/workflowOverview";

interface Props {
  steps: StepConfig[];
  merge: MergeConfig;
  /** Extraction input mode; names the preparation stage. */
  inputMode?: string;
  adaptiveReview?: boolean;
  adaptiveAgentCount?: number | null;
  adaptiveAgentRange?: AdaptiveAgentRange;
  /** Whether a run makes the document overview first. */
  overview?: boolean;
  /** Leave out checks that only prepare or tidy what other steps use. */
  hideBookkeeping?: boolean;
  selectedId: WaveSelection | null;
  onSelect: (id: WaveSelection) => void;
  /** Single-column layout for the designer sidebar. */
  compact?: boolean;
  /** A step card's right-click items, or null for a card without actions. */
  stepMenu?: (id: WaveSelection) => ReactNode | null;
}

/** Right-click and context-menu-key handlers for a step card, if it has a menu. */
type MenuProps = (id: WaveSelection) => {
  onContextMenu?: (event: MouseEvent<HTMLElement>) => void;
  onKeyDown?: (event: KeyboardEvent<HTMLElement>) => void;
};

export default function WaveDiagram({
  steps,
  merge,
  inputMode,
  adaptiveReview = false,
  adaptiveAgentCount = null,
  adaptiveAgentRange,
  overview,
  hideBookkeeping,
  selectedId,
  onSelect,
  compact = false,
  stepMenu,
}: Props) {
  const headingId = useId();
  const menu = useContextMenu<WaveSelection>();
  const menuProps: MenuProps = (id) =>
    stepMenu && stepMenu(id) !== null
      ? {
          onContextMenu: menu.onContextMenu(id),
          onKeyDown: (event) => void menu.onMenuKey(id, event),
        }
      : {};
  const model = buildOverview({
    steps,
    merge,
    inputMode,
    adaptiveReview,
    adaptiveAgentCount,
    adaptiveAgentRange,
    overview,
    hideBookkeeping,
  });
  const lastIndex = model.stages.length - 1;

  return (
    <section aria-labelledby={headingId} className={compact ? "px-4 py-4" : ""}>
      <header
        className={
          compact ? "space-y-2" : "flex items-center justify-between gap-4"
        }
      >
        <h3 id={headingId} className="text-ui-title font-semibold text-ink">
          Workflow overview
        </h3>
        <p className="text-ui-meta tabular-nums text-ink-muted">
          {summaryLine(model)}
        </p>
      </header>

      <ol className="mt-4">
        {model.stages.map((stage, index) => (
          <li key={stage.key} className="relative flex gap-3">
            <div
              className="relative flex w-6 flex-none justify-center"
              aria-hidden="true"
            >
              {index > 0 && (
                <span className="absolute top-0 h-2 w-px bg-line-strong dark:bg-line" />
              )}
              {index < lastIndex && (
                <span className="absolute bottom-0 top-8 w-px bg-line-strong dark:bg-line" />
              )}
              <StageMarker
                stage={stage}
                active={stage.nodes.some((node) => node.id === selectedId)}
              />
            </div>
            <div
              className={`min-w-0 flex-1 ${index < lastIndex ? "pb-2" : ""}`}
            >
              <StageBody
                stage={stage}
                compact={compact}
                selectedId={selectedId}
                onSelect={onSelect}
                menuProps={menuProps}
              />
            </div>
          </li>
        ))}
      </ol>

      {model.stepCount === 0 && (
        <p className="ml-9 mt-2 rounded-ui-md border border-dashed border-line-strong px-3 py-2.5 text-ui-meta text-ink-muted">
          No enabled steps yet.
        </p>
      )}
      {stepMenu && (
        <ContextMenu menu={menu} label="Step actions">
          {menu.target !== undefined && stepMenu(menu.target)}
        </ContextMenu>
      )}
    </section>
  );
}

// ── Header ──────────────────────────────────────────────────────────

function summaryLine(model: OverviewModel): string {
  return model.adaptive
    ? `${plural(model.stepCount, "saved step")} · ${model.adaptiveLabel} auto-selected specialists`
    : `${plural(model.stepCount, "step")} · up to ${plural(model.providerCalls, "model call")}`;
}

// ── Rail ────────────────────────────────────────────────────────────

function StageMarker({
  stage,
  active,
}: {
  stage: OverviewStage;
  active: boolean;
}) {
  const tone = active
    ? "border-selection-indicator bg-selection-soft text-ink"
    : stage.number !== null
      ? "border-line-strong bg-surface text-ink dark:border-line dark:text-ink-muted"
      : "border-line bg-sunken text-ink-muted";
  return (
    <span
      className={`relative z-ui-raised mt-2 grid h-6 w-6 place-items-center rounded-full border text-ui-meta font-semibold tabular-nums transition-colors ${tone}`}
    >
      {stage.number ?? <Icon name="branch" size="sm" />}
    </span>
  );
}

function StageBody({
  stage,
  compact,
  selectedId,
  onSelect,
  menuProps,
}: {
  stage: OverviewStage;
  compact: boolean;
  selectedId: WaveSelection | null;
  onSelect: (id: WaveSelection) => void;
  menuProps: MenuProps;
}) {
  if (stage.kind === "merge") {
    const node = stage.nodes[0];
    return (
      <Tooltip
        label={
          node.agents.length
            ? `${node.caption} · ${node.agents.map(agentName).join(" + ")}`
            : node.caption
        }
      >
        <button
          type="button"
          aria-label={node.label}
          data-review-stage={node.id}
          onClick={() => onSelect(node.id)}
          className={`flex w-full items-center gap-2 rounded-ui-md px-3 py-[11px] text-left transition-colors ${
            node.id === selectedId ? "bg-selection-soft" : "hover:bg-sunken"
          }`}
        >
          <span className="text-ui-label font-medium text-ink">
            {node.label}
          </span>
          {!compact && (
            <span className="truncate text-ui-meta text-ink-muted">
              {node.caption}
            </span>
          )}
        </button>
      </Tooltip>
    );
  }

  if (stage.kind === "single") {
    const node = stage.nodes[0];
    return (
      <StepCard
        node={node}
        selected={node.id === selectedId}
        onSelect={onSelect}
        menuProps={menuProps}
      />
    );
  }

  return (
    <div>
      <div className="flex items-baseline gap-1.5 px-3 pb-2 pt-[11px]">
        <span className="text-ui-label font-semibold text-ink">
          {stage.title}
        </span>
        {stage.caption && (
          <span className="text-ui-meta text-ink-muted">· {stage.caption}</span>
        )}
      </div>
      {stage.kind === "prepare" ? (
        <div className="grid grid-cols-2 gap-2">
          {stage.nodes.map((node) => (
            <PrepareTile
              key={node.id}
              node={node}
              compact={compact}
              selected={node.id === selectedId}
              onSelect={onSelect}
            />
          ))}
        </div>
      ) : (
        <div
          role="group"
          aria-label="Parallel steps"
          className={`grid gap-2 ${compact ? "grid-cols-1" : "grid-cols-2"}`}
        >
          {stage.nodes.map((node) => (
            <StepCard
              key={node.id}
              node={node}
              selected={node.id === selectedId}
              onSelect={onSelect}
              menuProps={menuProps}
            />
          ))}
        </div>
      )}
    </div>
  );
}

function PrepareTile({
  node,
  compact,
  selected,
  onSelect,
}: {
  node: OverviewNode;
  compact: boolean;
  selected: boolean;
  onSelect: (id: WaveSelection) => void;
}) {
  return (
    <Tooltip label={node.caption}>
      <Button
        aria-label={node.label}
        data-review-stage={node.id}
        onClick={() => onSelect(node.id)}
        align="start"
        className={`min-w-0 items-start gap-2 rounded-ui-md py-2 font-normal ${
          selected
            ? "border-selection-indicator bg-selection-soft"
            : "border-transparent bg-sunken hover:border-line-strong"
        }`}
      >
        <Icon
          name={node.id === "extraction" ? "file" : "search"}
          size="sm"
          keepSize
          className="mt-0.5 text-ink-muted"
        />
        <span className="min-w-0">
          <span className="block truncate text-ui-label font-medium text-ink">
            {node.label}
          </span>
          {!compact && (
            <span className="block truncate text-ui-meta text-ink-muted">
              {node.caption}
            </span>
          )}
        </span>
      </Button>
    </Tooltip>
  );
}

function StepCard({
  node,
  selected,
  onSelect,
  menuProps,
}: {
  node: OverviewNode;
  selected: boolean;
  onSelect: (id: WaveSelection) => void;
  menuProps: MenuProps;
}) {
  const captionId = useId();
  const detailsId = useId();
  // The tags show these on hover; a screen reader hears them with the card.
  const details = [node.condition, fanOutHint(node)].filter(Boolean).join(". ");
  const describedBy =
    [node.caption && captionId, details && detailsId]
      .filter(Boolean)
      .join(" ") || undefined;
  const tone = selected
    ? "border-selection-indicator ring-2 ring-selection-soft"
    : `${node.adaptive ? "border-dashed border-line-strong" : "border-line"} hover:border-line-strong hover:shadow-ui-2 dark:border-transparent dark:hover:border-line-strong dark:hover:shadow-none`;
  return (
    <Button
      aria-label={
        node.adaptive ? `${node.label} (${node.adaptive})` : node.label
      }
      aria-describedby={describedBy}
      data-review-stage={node.id}
      onClick={() => onSelect(node.id)}
      {...menuProps(node.id)}
      align="start"
      block
      className={`gap-3 rounded-ui-md bg-surface py-2.5 font-normal shadow-ui-1 transition-[border-color,box-shadow] duration-150 dark:bg-sunken dark:shadow-none ${tone}`}
    >
      <span className="min-w-0 flex-1">
        <span className="flex items-center gap-1.5">
          {/* Full text for a label the card cuts short. */}
          <span
            className="truncate text-ui-label font-medium text-ink"
            title={node.label}
          >
            {node.label}
          </span>
          <NodeTags node={node} />
        </span>
        {node.caption && (
          <span
            id={captionId}
            className="mt-0.5 block truncate text-ui-meta text-ink-muted"
          >
            {node.caption}
          </span>
        )}
        {details && (
          <span id={detailsId} className="sr-only">
            {details}
          </span>
        )}
      </span>
    </Button>
  );
}

function fanOutHint(node: OverviewNode): string | null {
  return node.fanOut === null
    ? null
    : `Runs once per item, up to ${plural(node.fanOut, "time")}`;
}

// ── Atoms ───────────────────────────────────────────────────────────

function NodeTags({ node }: { node: OverviewNode }) {
  return (
    <>
      {node.tools.includes("web") && <Tag>Web</Tag>}
      {node.fanOut !== null && (
        <HintedTag hint={fanOutHint(node)}>×{node.fanOut}</HintedTag>
      )}
      {node.condition && <HintedTag hint={node.condition}>If</HintedTag>}
    </>
  );
}

/** A tag explained on hover; the card repeats the words for screen readers. */
function HintedTag({
  hint,
  children,
}: {
  hint: string | null;
  children: ReactNode;
}) {
  return (
    <Tooltip label={hint}>
      <span className="inline-flex flex-none">
        <Tag>{children}</Tag>
      </span>
    </Tooltip>
  );
}
