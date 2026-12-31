// Parts of the Checks page beyond the folder's own checks: the list of tables
// and programs, slides held against the paper, how the folder was read, and
// the watched checks that stopped holding.

import { useState } from "react";
import { copyText } from "../../../lib/clipboard";
import type { FileLocation } from "../../../lib/fileLinks";
import {
  folderRows,
  readmeRows,
  readmeTable,
} from "../../../lib/project-map/derive";
import { plural } from "../../../lib/format";
import { deckReports } from "../../../lib/project-map/slides";
import type { MapCheck, ProjectMap } from "../../../lib/project-map/types";
import type { WatchChange, WatchedCheck } from "../../../lib/project-map/watch";
import { dateTimeLabel, relativeTime } from "../../../lib/time";
import Button from "../../../ui/Button";
import EmptyState from "../../../ui/EmptyState";
import { Icon } from "../../../ui/icons";
import Notice from "../../../ui/Notice";
import { ToneMark } from "./OverviewChecks";
import "./ChecksPage.css";

/** "3 need a look" beside a section's name; nothing when none does. */
export const NeedsLook = ({ count }: { count: number }) =>
  count > 0 && (
    <span className="map-heading-meta">
      {plural(count, "needs", "need")} a look
    </span>
  );

/**
 * The table a replication README carries, as the last row of the replication
 * checks: copied from the row, or opened in place.
 */
export function TablesListRow({ map }: { map: ProjectMap }) {
  const [open, setOpen] = useState(false);
  return (
    <li className="checks-list">
      <button
        type="button"
        className="checks-row"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <Icon name="table" />
        <span className="checks-title">List of tables and programs</span>
        <span className="checks-detail">
          For the README, filled in from the paper and the code.
        </span>
        <Icon name="chevron-right" />
      </button>
      <Button
        size="sm"
        variant="link"
        className="checks-action"
        onClick={() => void copyText(readmeTable(map), "the table as Markdown")}
      >
        Copy as Markdown
      </Button>
      {open && (
        <div
          className="checks-table"
          role="region"
          aria-label="List of tables and programs"
          tabIndex={0}
        >
          <table className="ui-table">
            <thead>
              <tr>
                <th scope="col">Table or figure</th>
                <th scope="col">Program</th>
                <th scope="col">Output file</th>
                <th scope="col">Note</th>
              </tr>
            </thead>
            <tbody>
              {readmeRows(map).map((row) => (
                <tr key={row.id}>
                  <td>{row.name}</td>
                  <td className="map-mono">
                    {row.program ? `${row.program}:${row.line}` : "–"}
                  </td>
                  <td className="map-mono">{row.file}</td>
                  <td>{row.note}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </li>
  );
}

/** Each slide deck's tables and figures against the paper's. */
export function SlidesSection({
  map,
  onOpenFile,
  onOpenExhibit,
}: {
  map: ProjectMap;
  onOpenFile: (location: FileLocation) => void;
  onOpenExhibit: (id: string) => void;
}) {
  const reports = deckReports(map).filter((report) => report.rows.length);
  if (!reports.length) return null;
  return (
    <section className="checks-section" aria-label="Slides">
      <div className="checks-head">
        <h2>
          Slides
          <NeedsLook
            count={reports.reduce((sum, report) => sum + report.attention, 0)}
          />
        </h2>
      </div>
      {reports.map((report) => (
        <div key={report.deck.path}>
          {reports.length > 1 && (
            <h3 className="checks-deck map-mono">{report.deck.path}</h3>
          )}
          <ul className="checks-rows">
            {report.rows.map((row) => (
              <li key={`${row.source}:${row.line}:${row.path}`}>
                <div className="checks-row checks-slide">
                  <ToneMark tone={row.tone} />
                  <span className="checks-title">{row.text}</span>
                  <button
                    type="button"
                    className="checks-path map-mono"
                    onClick={() =>
                      onOpenFile({ path: row.source, line: row.line })
                    }
                  >
                    {row.source}:{row.line}
                  </button>
                  {row.exhibit && (
                    <Button
                      size="sm"
                      variant="link"
                      className="checks-action -my-1"
                      onClick={() => onOpenExhibit(row.exhibit!.id)}
                    >
                      Show in the paper
                    </Button>
                  )}
                </div>
              </li>
            ))}
          </ul>
        </div>
      ))}
    </section>
  );
}

const ROLE_ICON = {
  paper: "manuscript",
  slides: "media",
  code: "code",
  outputs: "result",
  data: "data",
} as const;

/** How the folder's layout was read: where the paper, code and data are. */
export function FolderSection({
  map,
  onOpenFile,
  onWriteMap,
}: {
  map: ProjectMap;
  onOpenFile: (location: FileLocation) => void;
  onWriteMap: () => void;
}) {
  return (
    <section
      className="checks-section"
      aria-label="How Pipeline reads this folder"
    >
      <div className="checks-head">
        <h2>How Pipeline reads this folder</h2>
        <Button size="sm" variant="link" className="-my-1" onClick={onWriteMap}>
          Write a map for coding assistants…
        </Button>
      </div>
      <ul className="checks-rows">
        {folderRows(map).map((row) => (
          <li key={row.id}>
            <div className="checks-row checks-fact">
              <Icon name={ROLE_ICON[row.id]} />
              <span className="checks-title">{row.label}</span>
              <span className="checks-detail">
                <span className="map-mono">{row.where}</span> {row.detail}
              </span>
              {row.open && (
                <Button
                  size="sm"
                  variant="link"
                  className="checks-action -my-1"
                  onClick={() => onOpenFile({ path: row.open! })}
                >
                  Open
                </Button>
              )}
            </div>
          </li>
        ))}
      </ul>
      {!map.paper && (
        <div className="checks-note">
          <EmptyState
            compact
            title="No paper was found in this folder, in LaTeX, Quarto, R Markdown or Word, so there is no outline and no list of tables and figures yet."
          />
        </div>
      )}
    </section>
  );
}

/** Watched checks that stopped holding since they were last looked at. */
export function WatchNotice({
  fallen,
  onShow,
  onAcknowledge,
}: {
  fallen: {
    id: string;
    entry: WatchedCheck;
    check?: MapCheck;
    change?: WatchChange;
  }[];
  onShow: (id: string) => void;
  onAcknowledge: () => void;
}) {
  if (!fallen.length) return null;
  return (
    <Notice
      tone="warning"
      role="status"
      className="watch-notice"
      title={
        fallen.length === 1
          ? "A check you watch stopped holding."
          : `${fallen.length} checks you watch stopped holding.`
      }
      action={
        <Button size="sm" onClick={onAcknowledge}>
          Got it
        </Button>
      }
    >
      <ul>
        {fallen.map((item) => (
          <li key={item.id} className="flex flex-wrap items-baseline gap-x-2">
            <Button
              size="sm"
              variant="link"
              className="-my-1 text-left"
              onClick={() => onShow(item.id)}
            >
              {item.check?.title ?? item.id}
            </Button>
            <span>
              {item.change?.detail ?? item.check?.detail}
              {item.change && (
                <time
                  dateTime={item.change.at}
                  title={dateTimeLabel(item.change.at)}
                >
                  {` (${relativeTime(item.change.at)})`}
                </time>
              )}
            </span>
          </li>
        ))}
      </ul>
    </Notice>
  );
}
