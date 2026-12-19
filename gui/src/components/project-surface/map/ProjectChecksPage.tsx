import { useEffect, useRef, useState } from "react";
import useProjectMap from "../../../hooks/useProjectMap";
import useWatchedChecks from "../../../hooks/useWatchedChecks";
import { copyText } from "../../../lib/clipboard";
import type { FileLocation } from "../../../lib/fileLinks";
import {
  ago,
  attentionFirst,
  CHECK_GROUPS,
  readmeTable,
} from "../../../lib/project-map/derive";
import type { MapCheck } from "../../../lib/project-map/types";
import { Icon } from "../../../ui/icons";
import ProjectChecks from "../ProjectChecks";
import {
  CHECK_STATUS_LABEL,
  CheckMark,
  OverviewFolder,
} from "./OverviewChecks";
import AssistantsMapDialog from "./AssistantsMapDialog";
import { SlidesSection, WatchNotice } from "./ChecksExtras";
import "./ProjectMap.css";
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
        <ProjectChecks workspaceId={workspaceId} />
      </>
    );
  const found = checks?.checks ?? [];
  return (
    <>
      <p className="project-page-hint">
        {checks
          ? `${checks.meaning} Read ${ago(Date.parse(checks.checkedAt), Date.now())}.`
          : (error ?? (loading ? "Reading the folder…" : ""))}{" "}
        <button
          type="button"
          className="project-home-link"
          disabled={loading}
          onClick={reload}
        >
          {loading && checks ? "Reading…" : "Read again"}
        </button>
        {map && map.state !== "empty" && (
          <>
            {" · "}
            <button
              type="button"
              className="project-home-link"
              onClick={() => setAgents(true)}
            >
              Write a map for coding assistants…
            </button>
          </>
        )}
      </p>
      <WatchNotice
        fallen={watching.fallen}
        onShow={show}
        onAcknowledge={watching.acknowledge}
      />
      {checks && !found.length && (
        <section className="project-section">
          <p>
            No paper and no code were found in this folder, so there is nothing
            to check yet.
          </p>
        </section>
      )}
      {CHECK_GROUPS.map((group) => {
        const inGroup = attentionFirst(
          found.filter((check) => check.group === group.id),
        );
        if (!inGroup.length) return null;
        const attention = inGroup.filter(
          (check) => check.status === "attention",
        ).length;
        return (
          <section key={group.id} className="project-section checks-group">
            <h2>
              {group.label}
              <span className="map-heading-meta">
                {attention
                  ? `${attention} ${attention === 1 ? "needs" : "need"} a look`
                  : "nothing needs a look"}
              </span>
            </h2>
            <ul className="checks-rows">
              {inGroup.map((check) => (
                <li
                  key={check.id}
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
            </ul>
            {group.id === "replication" && map && map.exhibits.length > 0 && (
              <div className="space-y-2">
                <h3>List of tables and programs</h3>
                <p className="text-xs text-ink-muted">
                  The table a replication README carries, filled in from the
                  paper and the code. A blank program means no script was found
                  that writes the file.
                </p>
                <pre className="checks-readme" tabIndex={0}>
                  {readmeTable(map)}
                </pre>
                <button
                  type="button"
                  className="ui-button"
                  onClick={() =>
                    void copyText(readmeTable(map), "the table as Markdown")
                  }
                >
                  <Icon name="copy" />
                  Copy as Markdown
                </button>
              </div>
            )}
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
        <OverviewFolder
          flat
          map={map}
          onAction={(action) => {
            if (action.kind === "file") onOpenFile(action.location);
          }}
        />
      )}
      <ProjectChecks workspaceId={workspaceId} />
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
        <span className="map-check-title">
          {check.title}
          <span className="sr-only"> · {CHECK_STATUS_LABEL[check.status]}</span>
        </span>
        <span className="map-check-detail">{check.detail}</span>
        {expandable ? <Icon name="chevron-right" /> : <span />}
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
          aria-pressed={watched}
          onClick={onWatch}
        >
          {watched ? "Watching" : "Watch"}
        </button>
      </Tooltip>
      {expandable && open && (
        <ul className="checks-evidence">
          {check.evidence.map((item, index) => (
            <li key={`${item.path}:${item.line}:${index}`}>
              <p>
                {item.text}
                {item.path && (
                  <small className="map-mono">
                    {item.path}
                    {item.line ? `:${item.line}` : ""}
                  </small>
                )}
              </p>
              {item.exhibit ? (
                <button
                  type="button"
                  className="project-home-link"
                  onClick={() => onOpenExhibit(item.exhibit!)}
                >
                  Show
                </button>
              ) : (
                item.path && (
                  <button
                    type="button"
                    className="project-home-link"
                    onClick={() =>
                      onOpenFile({
                        path: item.path!,
                        line: item.line ?? undefined,
                      })
                    }
                  >
                    Open
                  </button>
                )
              )}
            </li>
          ))}
          {check.more > 0 && (
            <li>
              <p className="text-ink-muted">and {check.more} more.</p>
            </li>
          )}
        </ul>
      )}
    </>
  );
}
