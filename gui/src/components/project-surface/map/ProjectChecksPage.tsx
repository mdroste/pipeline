import { useEffect, useRef, useState } from "react";
import useProjectMap from "../../../hooks/useProjectMap";
import useWatchedChecks from "../../../hooks/useWatchedChecks";
import type { FileLocation } from "../../../lib/fileLinks";
import {
  ago,
  attentionFirst,
  CHECK_GROUPS,
} from "../../../lib/project-map/derive";
import type { MapCheck, MapEvidence } from "../../../lib/project-map/types";
import Button from "../../../ui/Button";
import { Icon } from "../../../ui/icons";
import ProjectChecks from "../ProjectChecks";
import { CHECK_STATUS_LABEL, CheckMark } from "./OverviewChecks";
import AssistantsMapDialog from "./AssistantsMapDialog";
import {
  FolderSection,
  NeedsLook,
  SlidesSection,
  TablesListRow,
  WatchNotice,
} from "./ChecksExtras";
import "./ProjectMap.css";
import "./ChecksPage.css";
import Tooltip from "../../../ui/Tooltip";

interface Props {
  workspaceId: string;
  root: string | null;
  stamp: unknown;
  active: boolean;
  /** A check another view asked to show, and a counter for asking again. */
  targetId?: string;
  targetRequest?: number;
  onOpenFile: (location: FileLocation) => void;
  onOpenExhibit: (id: string) => void;
  onAttachFolder: () => void;
}

/**
 * What can be checked from the folder alone, with the evidence for each
 * check. Nothing is run here, and no check says a result is right.
 */
export default function ProjectChecksPage({
  workspaceId,
  root,
  stamp,
  active,
  targetId,
  targetRequest,
  onOpenFile,
  onOpenExhibit,
  onAttachFolder,
}: Props) {
  const { map, checks, loading, error, reload } = useProjectMap({
    workspaceId,
    root,
    enabled: active,
    stamp,
    withChecks: true,
  });
  const [open, setOpen] = useState<Set<string>>(new Set());
  const [agents, setAgents] = useState(false);
  const watching = useWatchedChecks(workspaceId, checks);
  const rows = useRef(new Map<string, HTMLLIElement>());
  const show = (id: string) => {
    setOpen((old) => new Set(old).add(id));
    rows.current
      .get(id)
      ?.scrollIntoView?.({ block: "nearest", behavior: "auto" });
  };
  useEffect(() => {
    if (!targetId) return;
    show(targetId);
  }, [targetId, targetRequest, checks]);
  const toggle = (id: string) =>
    setOpen((old) => {
      const next = new Set(old);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  if (!root)
    return (
      <>
        <section className="project-section space-y-3">
          <p>
            Attach the project’s folder to check its references, its tables and
            figures, and its replication package.
          </p>
          <button type="button" className="ui-button" onClick={onAttachFolder}>
            Attach folder
          </button>
        </section>
        <ProjectChecks workspaceId={workspaceId} layout="row" />
      </>
    );
  const found = checks?.checks ?? [];
  return (
    <>
      <div className="project-page-head">
        <p className="project-page-hint">
          {checks?.meaning ?? error ?? (loading && "Reading the folder…")}
        </p>
        <div className="project-page-action checks-read">
          {checks && (
            <span>Read {ago(Date.parse(checks.checkedAt), Date.now())}</span>
          )}
          <Button size="sm" disabled={loading} onClick={reload}>
            {loading && checks ? "Reading…" : "Read again"}
          </Button>
        </div>
      </div>
      <WatchNotice
        fallen={watching.fallen}
        onShow={show}
        onAcknowledge={watching.acknowledge}
      />
      {checks && !found.length && (
        <p>
          No paper and no code were found in this folder, so there is nothing to
          check yet.
        </p>
      )}
      {CHECK_GROUPS.map((group) => {
        const inGroup = attentionFirst(
          found.filter((check) => check.group === group.id),
        );
        if (!inGroup.length) return null;
        return (
          <section key={group.id} className="checks-section">
            <div className="checks-head">
              <h2>
                {group.label}
                <NeedsLook
                  count={
                    inGroup.filter((check) => check.status === "attention")
                      .length
                  }
                />
              </h2>
            </div>
            <ul className="checks-rows">
              {inGroup.map((check) => (
                <li
                  key={check.id}
                  data-status={check.status}
                  ref={(node) => {
                    if (node) rows.current.set(check.id, node);
                    else rows.current.delete(check.id);
                  }}
                >
                  <CheckRow
                    check={check}
                    watched={Boolean(watching.watched[check.id])}
                    onWatch={() => watching.toggle(check)}
                    open={open.has(check.id)}
                    onToggle={() => toggle(check.id)}
                    onOpenFile={onOpenFile}
                    onOpenExhibit={onOpenExhibit}
                  />
                </li>
              ))}
              {group.id === "replication" && map && map.exhibits.length > 0 && (
                <TablesListRow map={map} />
              )}
            </ul>
          </section>
        );
      })}
      {map && (
        <SlidesSection
          map={map}
          onOpenFile={onOpenFile}
          onOpenExhibit={onOpenExhibit}
        />
      )}
      {map && map.state !== "empty" && (
        <FolderSection
          map={map}
          onOpenFile={onOpenFile}
          onWriteMap={() => setAgents(true)}
        />
      )}
      <ProjectChecks workspaceId={workspaceId} layout="row" />
      {map && (
        <AssistantsMapDialog
          workspaceId={workspaceId}
          map={map}
          open={agents}
          onClose={() => setAgents(false)}
          onWritten={reload}
        />
      )}
    </>
  );
}

function CheckRow({
  check,
  watched,
  onWatch,
  open,
  onToggle,
  onOpenFile,
  onOpenExhibit,
}: {
  check: MapCheck;
  watched: boolean;
  onWatch: () => void;
  open: boolean;
  onToggle: () => void;
  onOpenFile: (location: FileLocation) => void;
  onOpenExhibit: (id: string) => void;
}) {
  const expandable = check.evidence.length > 0;
  return (
    <>
      <button
        type="button"
        className="checks-row"
        aria-expanded={expandable ? open : undefined}
        disabled={!expandable}
        onClick={onToggle}
      >
        <CheckMark status={check.status} />
        <span className="checks-title">
          {check.title}
          <span className="sr-only"> · {CHECK_STATUS_LABEL[check.status]}</span>
        </span>
        <span className="checks-detail">{check.detail}</span>
        {expandable && <Icon name="chevron-right" />}
      </button>
      <Tooltip
        label={
          watched
            ? "Stop watching this check"
            : "Watch this check: Pipeline tells you when it stops holding"
        }
      >
        <button
          type="button"
          className="checks-watch"
          aria-label={`Watch ${check.title}`}
          aria-pressed={watched}
          onClick={onWatch}
        >
          <Icon name="eye" />
        </button>
      </Tooltip>
      {expandable && open && (
        <ul className="checks-evidence">
          {check.evidence.map((item, index) => (
            <Evidence
              key={`${item.path}:${item.line}:${index}`}
              item={item}
              // The replication checks quote a line of code; the others say
              // what was found in words.
              code={check.group === "replication"}
              onOpenFile={onOpenFile}
              onOpenExhibit={onOpenExhibit}
            />
          ))}
          {check.more > 0 && (
            <li>
              <span className="checks-more">and {check.more} more</span>
            </li>
          )}
        </ul>
      )}
    </>
  );
}

/** One file and line behind a check. The file's name opens it there. */
function Evidence({
  item,
  code,
  onOpenFile,
  onOpenExhibit,
}: {
  item: MapEvidence;
  code: boolean;
  onOpenFile: (location: FileLocation) => void;
  onOpenExhibit: (id: string) => void;
}) {
  return (
    <li data-unplaced={!item.path || undefined}>
      {item.path && (
        <button
          type="button"
          className="checks-path map-mono"
          onClick={() =>
            onOpenFile({ path: item.path!, line: item.line ?? undefined })
          }
        >
          {item.path}
          {item.line ? `:${item.line}` : ""}
        </button>
      )}
      <span className={code ? "map-mono" : undefined}>{item.text}</span>
      {item.exhibit && (
        <button
          type="button"
          className="checks-action"
          onClick={() => onOpenExhibit(item.exhibit!)}
        >
          Show
        </button>
      )}
    </li>
  );
}
