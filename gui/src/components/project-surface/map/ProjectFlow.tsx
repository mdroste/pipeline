// Flow: data, code, tables and figures, and the paper's sections in four fixed
// lanes. Selecting a node keeps what feeds it and what depends on it in view
// and fades the rest.

import { useLayoutEffect, useMemo, useRef, useState } from "react";
import "./ProjectTools.css";
import type { FileLocation } from "../../../lib/fileLinks";
import {
  FLOW_LANES,
  flowOf,
  reachedExhibits,
  related,
  type FlowNode,
} from "../../../lib/project-map/flow";
import { exhibitList } from "../../../lib/project-map/catchup";
import type { ProjectMap } from "../../../lib/project-map/types";

interface Curve {
  key: string;
  d: string;
  lit: boolean;
}

export default function ProjectFlow({
  map,
  onOpenFile,
  onShowExhibit,
}: {
  map: ProjectMap;
  onOpenFile: (location: FileLocation) => void;
  onShowExhibit: (id: string) => void;
}) {
  const flow = useMemo(() => flowOf(map), [map]);
  const [selected, setSelected] = useState<string | null>(null);
  const lit = useMemo(
    () => (selected ? related(flow.edges, selected) : null),
    [flow.edges, selected],
  );
  const host = useRef<HTMLDivElement>(null);
  const [curves, setCurves] = useState<Curve[]>([]);
  const [size, setSize] = useState({ width: 0, height: 0 });

  // Curves are drawn between the nodes where the layout put them.
  useLayoutEffect(() => {
    const element = host.current;
    if (!element) return;
    const draw = () => {
      const box = element.getBoundingClientRect();
      const place = new Map<string, DOMRect>();
      for (const node of element.querySelectorAll<HTMLElement>("[data-node]"))
        place.set(node.dataset.node!, node.getBoundingClientRect());
      setSize({ width: box.width, height: box.height });
      setCurves(
        flow.edges.flatMap((edge) => {
          const from = place.get(edge.from);
          const to = place.get(edge.to);
          if (!from || !to) return [];
          const x1 = from.right - box.left;
          const y1 = from.top + from.height / 2 - box.top;
          const x2 = to.left - box.left;
          const y2 = to.top + to.height / 2 - box.top;
          const bend = Math.max(24, (x2 - x1) / 2);
          return [
            {
              key: `${edge.from}>${edge.to}`,
              d: `M${x1},${y1} C${x1 + bend},${y1} ${x2 - bend},${y2} ${x2},${y2}`,
              lit: Boolean(lit?.has(edge.from) && lit.has(edge.to)),
            },
          ];
        }),
      );
    };
    draw();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(draw);
    observer.observe(element);
    return () => observer.disconnect();
  }, [flow, lit]);

  if (!flow.nodes.length)
    return (
      <p className="exhibits-note">
        The map found no script that reads or writes the paper’s files, so there
        is no flow to draw.
      </p>
    );

  const chosen = flow.nodes.find((node) => node.id === selected) ?? null;
  const reached = lit ? reachedExhibits(map, lit) : [];
  return (
    <div className="map-flow">
      <div
        ref={host}
        className="map-flow-lanes"
        data-selecting={selected ? "" : undefined}
      >
        <svg
          className="map-flow-curves"
          width={size.width}
          height={size.height}
          aria-hidden="true"
        >
          {curves.map((curve) => (
            <path
              key={curve.key}
              d={curve.d}
              data-lit={curve.lit ? "" : undefined}
            />
          ))}
        </svg>
        {FLOW_LANES.map((lane) => (
          <section key={lane.id} aria-label={lane.label}>
            <h3>{lane.label}</h3>
            <ul>
              {flow.nodes
                .filter((node) => node.lane === lane.id)
                .map((node) => (
                  <li key={node.id}>
                    <button
                      type="button"
                      data-node={node.id}
                      data-tone={node.tone}
                      data-dim={lit && !lit.has(node.id) ? "" : undefined}
                      aria-pressed={selected === node.id}
                      title={node.path ?? node.detail ?? node.label}
                      onClick={() =>
                        setSelected(selected === node.id ? null : node.id)
                      }
                    >
                      <span>{node.label}</span>
                      {node.detail && <small>{node.detail}</small>}
                    </button>
                  </li>
                ))}
            </ul>
            {flow.hidden[lane.id] ? (
              <p className="map-flow-more">
                and {flow.hidden[lane.id]} more not drawn
              </p>
            ) : null}
          </section>
        ))}
      </div>
      <div className="map-flow-detail" aria-live="polite">
        {chosen ? (
          <>
            <p>
              <strong>{chosen.label}</strong>{" "}
              {reached.length
                ? `leads to or comes from ${exhibitList(reached)}.`
                : "links to no table or figure the map found."}
            </p>
            <NodeActions
              node={chosen}
              onOpenFile={onOpenFile}
              onShowExhibit={onShowExhibit}
            />
          </>
        ) : (
          <p>
            Select a file, table or section to see what feeds it and what
            depends on it.
          </p>
        )}
      </div>
    </div>
  );
}

function NodeActions({
  node,
  onOpenFile,
  onShowExhibit,
}: {
  node: FlowNode;
  onOpenFile: (location: FileLocation) => void;
  onShowExhibit: (id: string) => void;
}) {
  if (node.lane === "exhibits" && node.targetId)
    return (
      <button
        type="button"
        className="ui-button"
        onClick={() => onShowExhibit(node.targetId!)}
      >
        Show details
      </button>
    );
  if (!node.path) return null;
  return (
    <button
      type="button"
      className="ui-button"
      onClick={() => onOpenFile({ path: node.path!, line: node.line })}
    >
      Open {node.lane === "paper" ? "section" : "file"}
    </button>
  );
}
