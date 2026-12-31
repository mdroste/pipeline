// Flow: data, code, tables and figures, and the paper's sections in four fixed
// lanes. Selecting a node keeps what feeds it and what depends on it in view
// and fades the rest.

import { useLayoutEffect, useMemo, useRef, useState } from "react";
import "./ProjectTools.css";
import type { FileLocation } from "../../../lib/fileLinks";
import {
  FLOW_LANES,
  buildFlow,
  projectFlow,
  traceFlow,
  type FlowLane,
  reachedExhibits,
  type FlowNode,
} from "../../../lib/project-map/flow";
import { exhibitList } from "../../../lib/project-map/catchup";
import { STATE_LABEL } from "../../../lib/project-map/derive";
import type { ProjectMap } from "../../../lib/project-map/types";
import Button from "../../../ui/Button";
import EmptyState from "../../../ui/EmptyState";
import Notice from "../../../ui/Notice";
import TextField from "../../../ui/TextField";
import Tooltip from "../../../ui/Tooltip";

interface Curve {
  key: string;
  d: string;
  lit: boolean;
}

export default function ProjectFlow({
  map,
  onOpenFile,
  onShowExhibit,
  initialExhibit,
}: {
  initialExhibit?: string | null;
  map: ProjectMap;
  onOpenFile: (location: FileLocation) => void;
  onShowExhibit: (id: string) => void;
}) {
  const graph = useMemo(() => buildFlow(map), [map]);
  const [selection, setSelected] = useState<string | null>(
    initialExhibit ? "exhibit:" + initialExhibit : null,
  );
  const chosen = graph.nodes.find((n) => n.id === selection);
  const selected = chosen?.id ?? null;
  const flow = useMemo(
    () => projectFlow(graph, map, selected),
    [graph, map, selected],
  );
  const { up, down, lit } = useMemo(() => {
    const up = traceFlow(graph.edges, selected ? [selected] : [], true),
      down = traceFlow(graph.edges, selected ? [selected] : []);
    return { up, down, lit: selected ? new Set([...up, ...down]) : null };
  }, [graph, selected]);
  const [query, setQuery] = useState("");
  const [laneFilter, filterLane] = useState<FlowLane | null>(null);
  const find = useRef<HTMLInputElement>(null);
  const queryText = query.trim().toLocaleLowerCase();
  const matched =
    laneFilter || queryText
      ? graph.nodes.filter(
          (node) =>
            (!laneFilter || node.lane === laneFilter) &&
            [node.path, node.label, node.detail]
              .join(" ")
              .toLocaleLowerCase()
              .includes(queryText),
        )
      : [];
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
      <EmptyState title="Pipeline found no script that reads or writes the paper’s files, so there is no flow to draw." />
    );

  const list = (nodes: FlowNode[]) => (
    <ul className="flow-records">
      {nodes.map((node) => (
        <li key={node.id}>
          <button
            type="button"
            aria-pressed={node.id === selected}
            onClick={() => setSelected(node.id)}
          >
            {node.label}
            {node.path && node.path !== node.label && (
              <small> · {node.path}</small>
            )}
            {node.line ? ` · line ${node.line}` : ""}
          </button>
        </li>
      ))}
    </ul>
  );
  const exhibit =
    chosen?.lane === "exhibits"
      ? map.exhibits.find((item) => item.id === chosen.targetId)
      : null;
  const reached = lit ? reachedExhibits(map, lit) : [];
  return (
    <div className="map-flow">
      <div className="flow-search">
        <TextField
          type="search"
          ref={find}
          label="Find a flow record"
          hideLabel
          placeholder="Find a file, table or section…"
          value={query}
          onChange={(e) => setQuery(e.currentTarget.value)}
        />
        {laneFilter && (
          <Button onClick={() => filterLane(null)}>
            Clear {FLOW_LANES.find((l) => l.id === laneFilter)?.label} filter
          </Button>
        )}
        {!map.coverage.complete && (
          <Notice tone="warning">
            Some project files couldn’t be read, so the flow may be incomplete.
          </Notice>
        )}
        {(laneFilter || queryText) && (
          <div>
            <p role="status">{matched.length} matching records</p>
            {list(matched)}
          </div>
        )}
      </div>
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
                    <Tooltip label={node.path ?? node.detail ?? node.label}>
                      <button
                        type="button"
                        data-node={node.id}
                        data-tone={node.tone}
                        data-dim={lit && !lit.has(node.id) ? "" : undefined}
                        aria-pressed={selected === node.id}
                        onClick={() =>
                          setSelected(selected === node.id ? null : node.id)
                        }
                      >
                        <span>{node.label}</span>
                        {node.detail && <small>{node.detail}</small>}
                      </button>
                    </Tooltip>
                  </li>
                ))}
            </ul>
            {flow.hidden[lane.id] ? (
              <button
                type="button"
                className="map-flow-more"
                onClick={() => {
                  filterLane(lane.id);
                  setQuery("");
                  find.current?.focus();
                }}
              >
                All {graph.nodes.filter((node) => node.lane === lane.id).length}{" "}
                {lane.label.toLowerCase()} · {flow.hidden[lane.id]} hidden in
                diagram
              </button>
            ) : null}
          </section>
        ))}
      </div>
      <div className="map-flow-detail" aria-live="polite">
        {chosen ? (
          <>
            <p>
              <strong>
                {chosen.lane === "exhibits" || chosen.lane === "paper"
                  ? [chosen.label, chosen.path].filter(Boolean).join(" · ")
                  : (chosen.path ?? chosen.label)}
                {chosen.line ? ` · line ${chosen.line}` : ""}
              </strong>{" "}
              {reached.length
                ? `leads to or comes from ${exhibitList(reached)}.`
                : "links to no table or figure the map found."}
            </p>
            <NodeActions
              node={chosen}
              onOpenFile={onOpenFile}
              onShowExhibit={onShowExhibit}
            />
            {exhibit && (
              <div className="w-full">
                <p>
                  {STATE_LABEL[exhibit.state.state]}
                  {exhibit.state.because && ` · ${exhibit.state.because}`}
                </p>
                <div className="flex flex-col items-start">
                  {exhibit.files.flatMap((file) =>
                    file.producers.map((producer) => (
                      <Button
                        size="sm"
                        variant="link"
                        align="start"
                        key={JSON.stringify([
                          file.path,
                          producer.script,
                          producer.line,
                        ])}
                        onClick={() =>
                          onOpenFile({
                            path: producer.script,
                            line: producer.line,
                          })
                        }
                      >
                        Produced by {producer.script} · line {producer.line}
                      </Button>
                    )),
                  )}
                </div>
              </div>
            )}
            {(
              [
                ["Upstream", up],
                ["Downstream", down],
              ] as const
            ).map(([title, direction]) => {
              const items = graph.nodes.filter(
                (node) => node.id !== selected && direction.has(node.id),
              );
              return items.length ? (
                <section className="w-full" key={title}>
                  <h3>
                    {title} · {items.length}
                  </h3>
                  {list(items)}
                </section>
              ) : null;
            })}
          </>
        ) : (
          <EmptyState
            compact
            title="Select a file, table or section to see what feeds it and what depends on it."
          />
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
      <Button onClick={() => onShowExhibit(node.targetId!)}>
        Show details
      </Button>
    );
  if (!node.path) return null;
  return (
    <Button onClick={() => onOpenFile({ path: node.path!, line: node.line })}>
      Open {node.lane === "paper" ? "section" : "file"}
    </Button>
  );
}
