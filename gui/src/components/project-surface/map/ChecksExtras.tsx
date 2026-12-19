// Parts of the Checks page beyond the folder's own checks: slides held against
// the paper, and the watched checks that stopped holding.

import type { FileLocation } from "../../../lib/fileLinks";
import { deckReports } from "../../../lib/project-map/slides";
import type { MapCheck, ProjectMap } from "../../../lib/project-map/types";
import type { WatchChange, WatchedCheck } from "../../../lib/project-map/watch";
import { relativeTime } from "../../../lib/time";
import Button from "../../../ui/Button";
import Notice from "../../../ui/Notice";
import "./ProjectTools.css";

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
  const attention = reports.reduce((sum, report) => sum + report.attention, 0);
  return (
    <section className="project-section checks-group" aria-label="Slides">
      <h2>
        Slides
        <span className="map-heading-meta">
          {attention
            ? `${attention} ${attention === 1 ? "needs" : "need"} a look`
            : "in step with the paper"}
        </span>
      </h2>
      {reports.map((report) => (
        <div key={report.deck.path} className="slides-deck">
          <h3 className="map-mono">{report.deck.path}</h3>
          <ul className="map-list">
            {report.rows.map((row) => (
              <li
                key={`${row.source}:${row.line}:${row.path}`}
                data-tone={
                  row.tone === "attention" || row.tone === "error"
                    ? row.tone
                    : undefined
                }
              >
                <div>
                  <span>{row.text}</span>
                </div>
                <div>
                  <button
                    type="button"
                    className="project-home-link map-mono"
                    onClick={() =>
                      onOpenFile({ path: row.source, line: row.line })
                    }
                  >
                    {row.source}:{row.line}
                  </button>
                  {row.exhibit && (
                    <button
                      type="button"
                      className="project-home-link"
                      onClick={() => onOpenExhibit(row.exhibit!.id)}
                    >
                      Show in the paper
                    </button>
                  )}
                </div>
              </li>
            ))}
          </ul>
        </div>
      ))}
      <p className="text-xs text-ink-muted">
        Read from the decks’ \includegraphics and \input lines. A deck that
        shows a different file than the paper may be showing an older copy.
      </p>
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
          <li key={item.id}>
            <button
              type="button"
              className="project-home-link"
              onClick={() => onShow(item.id)}
            >
              {item.check?.title ?? item.id}
            </button>
            <span>
              {" "}
              {item.change?.detail ?? item.check?.detail}
              {item.change ? ` (${relativeTime(item.change.at)})` : ""}
            </span>
          </li>
        ))}
      </ul>
    </Notice>
  );
}
