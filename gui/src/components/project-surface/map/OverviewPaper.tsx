import { Fragment, useState } from "react";
import {
  exhibitName,
  exhibitRuns,
  outlineSummary,
  sectionRows,
  statusFacts,
  statusPills,
} from "../../../lib/project-map/derive";
import type { ProjectMap } from "../../../lib/project-map/types";
import type { OverviewAction } from "../../../lib/project-overview/types";
import { Icon } from "../../../ui/icons";
import { ExhibitStateBadge } from "./ExhibitGlyph";

const RUN_BREAK = " · ";
const openFile = (path: string, line?: number): OverviewAction => ({
  kind: "file",
  label: "Open",
  location: { path, line },
});
const openExhibit = (id?: string): OverviewAction => ({
  kind: "tab",
  label: "Open",
  tab: "exhibits",
  targetId: id,
});

/**
 * The line under the project's name: the paper's file, its last build, its
 * length, and a short count of what needs a look.
 */
export function OverviewStatus({
  map,
  onAction,
}: {
  map: ProjectMap;
  onAction: (action: OverviewAction) => void;
}) {
  if (!map.paper) return null;
  const facts = statusFacts(map, Date.now());
  return (
    <div className="map-status" aria-label="Paper status">
      <p>
        <button
          type="button"
          className="map-path"
          title={`Open ${map.paper.root}`}
          onClick={() => onAction(openFile(map.paper!.root))}
        >
          {map.paper.root.split("/").at(-1)}
        </button>
        {facts.map((fact) => (
          <span key={fact}> · {fact}</span>
        ))}
      </p>
      {statusPills(map).map((pill) => (
        <button
          key={pill.id}
          type="button"
          className="map-pill"
          data-tone={pill.tone}
          onClick={() =>
            onAction({ kind: "tab", label: pill.label, tab: pill.tab })
          }
        >
          <i aria-hidden="true" className="ui-status-dot" />
          {pill.label}
        </button>
      ))}
    </div>
  );
}

/**
 * The paper as an outline: each section with the tables and figures its text
 * discusses, named in a few words, and its open items. A section's exhibits
 * open into a list on request, so a paper with forty of them stays an outline.
 */
export default function OverviewPaper({
  map,
  changes,
  onAction,
}: {
  map: ProjectMap;
  /** Who changed each section since the last visit, by section id. */
  changes?: Record<string, { who: string; when: string }>;
  onAction: (action: OverviewAction) => void;
}) {
  const paper = map.paper;
  if (!paper) return null;
  const rows = sectionRows(map, changes);
  const word = paper.format === "word";
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const toggle = (id: string) =>
    setOpen((current) => {
      const next = new Set(current);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  return (
    <section className="overview-card map-paper" aria-label="Paper">
      <div className="overview-card-heading">
        <h2>
          Paper
          <span className="map-heading-meta">
            <span className="map-mono">{paper.root}</span>
            {rows.length > 0 && ` · ${outlineSummary(map)}`}
          </span>
        </h2>
        <button
          type="button"
          className="project-home-link"
          onClick={() => onAction(openFile(paper.root))}
        >
          Open source →
        </button>
      </div>
      {paper.title && (
        <div className="map-paper-front">
          <h3>{paper.title}</h3>
          {paper.authors && <p className="overview-meta">{paper.authors}</p>}
        </div>
      )}
      {rows.length > 0 && (
        <table className="map-sections">
          <thead>
            <tr>
              <th scope="col" colSpan={2}>
                Section
              </th>
              <th scope="col">Tables and figures</th>
              <th scope="col">Open items</th>
            </tr>
          </thead>
          <tbody>
            {rows.map(({ section, exhibits, items }) => {
              const shown = open.has(section.id) && exhibits.length > 0;
              const listId = `map-section-exhibits-${section.id}`;
              return (
                <Fragment key={section.id}>
                  <tr>
                    <td className="map-section-number">{section.number}</td>
                    <th scope="row">
                      <button
                        type="button"
                        className="map-section-title"
                        title={
                          word
                            ? `Open ${section.path}`
                            : `Open ${section.path} at line ${section.line}`
                        }
                        onClick={() =>
                          onAction(
                            // The Files viewer shows a Word paper's text, but
                            // cannot go to a paragraph.
                            word
                              ? openFile(section.path)
                              : openFile(section.path, section.line),
                          )
                        }
                      >
                        {section.title}
                      </button>
                    </th>
                    <td>
                      {exhibits.length > 0 && (
                        <button
                          type="button"
                          className="map-section-toggle"
                          aria-expanded={shown}
                          aria-controls={shown ? listId : undefined}
                          title={`${shown ? "Hide" : "List"} the tables and figures this section discusses`}
                          onClick={() => toggle(section.id)}
                        >
                          <Icon name="chevron-right" />
                          {/* A line breaks between tables and figures, never inside a run. */}
                          <span>
                            {exhibitRuns(exhibits)
                              .split(RUN_BREAK)
                              .flatMap((run, index) => [
                                index > 0 && RUN_BREAK,
                                <span key={run} className="map-section-run">
                                  {run}
                                </span>,
                              ])}
                          </span>
                        </button>
                      )}
                    </td>
                    <td className="map-section-items">
                      {items.map((item) =>
                        item.change ? (
                          <span key={item.text} className="map-section-change">
                            {item.text}
                          </span>
                        ) : (
                          <span
                            key={item.text}
                            className={`ui-status ui-status--${item.tone}`}
                          >
                            <i aria-hidden="true" className="ui-status-dot" />
                            {item.text}
                          </span>
                        ),
                      )}
                    </td>
                  </tr>
                  {shown && (
                    <tr className="map-section-detail">
                      <td />
                      <td colSpan={3}>
                        <ul
                          id={listId}
                          className="map-section-list"
                          aria-label={`Tables and figures in ${section.title}`}
                        >
                          {exhibits.map((exhibit) => (
                            <li key={exhibit.id}>
                              <button
                                type="button"
                                className="map-section-exhibit"
                                title={`Open ${exhibitName(exhibit)}`}
                                onClick={() =>
                                  onAction(openExhibit(exhibit.id))
                                }
                              >
                                <strong>{exhibitName(exhibit)}</strong>
                                <span className="map-section-caption">
                                  {exhibit.caption ??
                                    exhibit.label ??
                                    "No caption"}
                                  {/* It is listed where it sits, for want of a better place. */}
                                  {exhibit.discussedIn === null &&
                                    " · not mentioned in the text"}
                                </span>
                                <ExhibitStateBadge
                                  state={exhibit.state.state}
                                />
                              </button>
                            </li>
                          ))}
                        </ul>
                      </td>
                    </tr>
                  )}
                </Fragment>
              );
            })}
          </tbody>
        </table>
      )}
    </section>
  );
}
