// Flow: the map in four fixed lanes, data to code to tables and figures to the
// paper, so a selection shows what feeds a node and what depends on it.

import {
  exhibitName,
  exhibitSection,
  fileName,
  isBehind,
  stateTone,
  type MapTone,
} from "./derive";
import type { MapExhibit, ProjectMap } from "./types";

export type FlowLane = "data" | "code" | "exhibits" | "paper";
export const FLOW_LANES: { id: FlowLane; label: string }[] = [
  { id: "data", label: "Data" },
  { id: "code", label: "Code" },
  { id: "exhibits", label: "Tables & figures" },
  { id: "paper", label: "Paper" },
];
export interface FlowNode {
  id: string;
  lane: FlowLane;
  label: string;
  /** The file to open, or the exhibit or section id. */
  path?: string;
  line?: number;
  targetId?: string;
  tone: MapTone;
  detail?: string;
}
export interface FlowEdge {
  from: string;
  to: string;
}
export interface Flow {
  nodes: FlowNode[];
  edges: FlowEdge[];
  /** Nodes left out of each lane to keep it readable. */
  hidden: Partial<Record<FlowLane, number>>;
}

/** The most nodes drawn in one lane before the rest are counted instead. */
export const LANE_LIMIT = 18;
const CODE = /\.(do|ado|r|py|jl|m|sas|sh|ipynb|qmd|rmd)$/i;

const sectionName = (map: ProjectMap, id: string) => {
  const section = map.sections.find((item) => item.id === id);
  return section
    ? `${section.number ? `${section.number} ` : ""}${section.title}`
    : id;
};

/** Every node and edge, before any lane is cut short. */
function whole(map: ProjectMap): { nodes: FlowNode[]; edges: FlowEdge[] } {
  const nodes = new Map<string, FlowNode>();
  const edges: FlowEdge[] = [];
  const edge = (from: string, to: string) => {
    if (!edges.some((item) => item.from === from && item.to === to))
      edges.push({ from, to });
  };
  const exhibitFiles = new Set(
    map.exhibits.flatMap((exhibit) => exhibit.files.map((file) => file.path)),
  );
  const readers = new Set(
    map.scripts.flatMap((script) => script.reads.map((link) => link.path)),
  );
  for (const script of map.scripts) {
    if (!script.reads.length && !script.writes.length) continue;
    nodes.set(`code:${script.path}`, {
      id: `code:${script.path}`,
      lane: "code",
      label: fileName(script.path),
      path: script.path,
      tone: "idle",
      detail: script.order !== null ? `Step ${script.order + 1}` : undefined,
    });
    for (const link of script.reads) {
      if (CODE.test(link.path)) continue;
      const id = `data:${link.path}`;
      if (!nodes.has(id))
        nodes.set(id, {
          id,
          lane: "data",
          label: fileName(link.path),
          path: link.path,
          tone: "idle",
        });
      edge(id, `code:${script.path}`);
    }
    // A file one script writes and another reads is data in between.
    for (const link of script.writes) {
      if (exhibitFiles.has(link.path) || !readers.has(link.path)) continue;
      const id = `data:${link.path}`;
      if (!nodes.has(id))
        nodes.set(id, {
          id,
          lane: "data",
          label: fileName(link.path),
          path: link.path,
          tone: "idle",
          detail: "Written by code",
        });
      edge(`code:${script.path}`, id);
    }
  }
  for (const exhibit of map.exhibits) {
    const id = `exhibit:${exhibit.id}`;
    nodes.set(id, {
      id,
      lane: "exhibits",
      label: exhibitName(exhibit),
      targetId: exhibit.id,
      tone: stateTone(exhibit.state.state),
      detail: exhibit.caption ?? undefined,
    });
    for (const file of exhibit.files)
      for (const producer of file.producers)
        if (nodes.has(`code:${producer.script}`))
          edge(`code:${producer.script}`, id);
    const home = exhibitSection(exhibit);
    if (home) {
      const top = topSection(map, home);
      const sectionId = `section:${top}`;
      if (!nodes.has(sectionId)) {
        const section = map.sections.find((item) => item.id === top);
        nodes.set(sectionId, {
          id: sectionId,
          lane: "paper",
          label: sectionName(map, top),
          path: section?.path,
          line: section?.line,
          targetId: top,
          tone: "idle",
        });
      }
      edge(id, sectionId);
    }
  }
  // Sections in the paper's order, the rest in reading order.
  const order = new Map(
    map.sections.map((section, index) => [section.id, index]),
  );
  const sorted = [...nodes.values()].sort((a, b) =>
    a.lane === "paper" && b.lane === "paper"
      ? (order.get(a.targetId ?? "") ?? 0) - (order.get(b.targetId ?? "") ?? 0)
      : 0,
  );
  return { nodes: sorted, edges };
}

function topSection(map: ProjectMap, id: string): string {
  let section = map.sections.find((item) => item.id === id);
  while (section?.parent) {
    const parent = map.sections.find((item) => item.id === section!.parent);
    if (!parent) break;
    section = parent;
  }
  return section?.id ?? id;
}

/** Everything upstream and downstream of `id`, itself included. */
export function related(edges: FlowEdge[], id: string): Set<string> {
  const seen = new Set([id]);
  const walk = (step: (edge: FlowEdge) => [string, string]) => {
    const queue = [id];
    while (queue.length) {
      const at = queue.shift()!;
      for (const item of edges) {
        const [from, to] = step(item);
        if (from === at && !seen.has(to)) {
          seen.add(to);
          queue.push(to);
        }
      }
    }
  };
  walk((edge) => [edge.from, edge.to]);
  walk((edge) => [edge.to, edge.from]);
  return seen;
}

/**
 * The flow, with each lane cut to `LANE_LIMIT` nodes. What leads to a table
 * or figure that is behind is kept first, then what links to anything.
 */
export function flowOf(map: ProjectMap, limit = LANE_LIMIT): Flow {
  const { nodes, edges } = whole(map);
  const stale = new Set<string>();
  for (const exhibit of map.exhibits.filter(isBehind))
    for (const id of related(edges, `exhibit:${exhibit.id}`)) stale.add(id);
  const linked = new Set(edges.flatMap((edge) => [edge.from, edge.to]));
  const kept: FlowNode[] = [];
  const hidden: Flow["hidden"] = {};
  for (const lane of FLOW_LANES) {
    const inLane = nodes.filter((node) => node.lane === lane.id);
    const rank = (node: FlowNode) =>
      (stale.has(node.id) ? 0 : 2) + (linked.has(node.id) ? 0 : 1);
    const chosen = new Set(
      [...inLane]
        .sort((a, b) => rank(a) - rank(b))
        .slice(0, limit)
        .map((node) => node.id),
    );
    kept.push(...inLane.filter((node) => chosen.has(node.id)));
    if (inLane.length > chosen.size)
      hidden[lane.id] = inLane.length - chosen.size;
  }
  const ids = new Set(kept.map((node) => node.id));
  return {
    nodes: kept,
    edges: edges.filter((edge) => ids.has(edge.from) && ids.has(edge.to)),
    hidden,
  };
}

/** The exhibits a selection reaches, for a line under the flow. */
export function reachedExhibits(
  map: ProjectMap,
  selection: Set<string>,
): MapExhibit[] {
  return map.exhibits.filter((exhibit) =>
    selection.has(`exhibit:${exhibit.id}`),
  );
}
