import { unified } from "unified";
import remarkParse from "remark-parse";
import remarkGfm from "remark-gfm";
import remarkMath from "remark-math";

export const REPORT_CHUNK_CHARS = 80_000;
export interface ReportChunk {
  title: string;
  markdown: string;
  plain: boolean;
}
interface TreeNode {
  type: string;
  identifier?: string;
  children?: TreeNode[];
  position?: { start: { offset?: number }; end: { offset?: number } };
}
const REFERENCE_TYPES = new Set([
  "linkReference",
  "imageReference",
  "footnoteReference",
]);
const definitionKey = (node: TreeNode) =>
  `${/^footnote/.test(node.type) ? "footnote" : "link"}:${node.identifier}`;
/** Definitions a node refers to; a link and a footnote with the same label
 *  stay distinct. */
function collectReferences(node: TreeNode, into: Set<string>) {
  if (REFERENCE_TYPES.has(node.type) && node.identifier)
    into.add(definitionKey(node));
  node.children?.forEach((child) => collectReferences(child, into));
}
/** Split at Markdown block boundaries. Oversized single blocks remain readable
 * as paged source text; never cut a code fence and render its contents as prose. */
export function splitReport(
  markdown: string,
  limit = REPORT_CHUNK_CHARS,
): ReportChunk[] {
  if (markdown.length <= limit)
    return [{ title: "Report", markdown, plain: false }];
  const tree = unified()
    .use(remarkParse)
    .use(remarkGfm)
    .use(remarkMath)
    .parse(markdown);
  const nodes = tree.children as TreeNode[];
  const chunks: Array<ReportChunk & { from: number; to: number }> = [];
  let start = 0;
  let end = 0;
  let title = "Report";
  const definitions = nodes
    .filter(
      (node) =>
        (node.type === "definition" || node.type === "footnoteDefinition") &&
        node.identifier,
    )
    .map((node) => {
      const references = new Set<string>();
      collectReferences(node, references);
      return {
        key: definitionKey(node),
        at: node.position?.start.offset ?? 0,
        text: markdown.slice(
          node.position?.start.offset,
          node.position?.end.offset,
        ),
        references,
      };
    });
  const push = () => {
    if (end > start)
      chunks.push({
        title,
        markdown: markdown.slice(start, end),
        plain: false,
        from: start,
        to: end,
      });
    start = end;
  };
  for (const node of tree.children) {
    const nodeStart = node.position?.start.offset ?? end;
    const nodeEnd = node.position?.end.offset ?? nodeStart;
    if (nodeEnd - start > limit && end > start) push();
    if (node.type === "heading" && (end === start || node.depth <= 2)) {
      push();
      title = markdown
        .slice(nodeStart, nodeEnd)
        .replace(/^#+\s*/, "")
        .replace(/\s*#+\s*$/, "");
    }
    if (nodeEnd - start > limit) {
      for (let offset = start; offset < nodeEnd; offset += limit) {
        const to = Math.min(offset + limit, nodeEnd);
        chunks.push({
          title: title + " · continued",
          markdown: markdown.slice(offset, to),
          plain: true,
          from: offset,
          to,
        });
      }
      start = nodeEnd;
    }
    end = nodeEnd;
  }
  end = markdown.length;
  push();
  // Definitions do not render on their own and may be referenced from any
  // part. Each part carries only those it refers to and does not hold, so a
  // search does not match parts where the footnote text never appears.
  return chunks.map(({ from, to, ...chunk }) => {
    if (chunk.plain || !definitions.length) return chunk;
    const wanted = new Set<string>();
    for (const node of nodes) {
      const at = node.position?.start.offset ?? -1;
      if (at >= from && at < to) collectReferences(node, wanted);
    }
    // A carried footnote can itself cite a link or another footnote.
    const carried = new Set(
      definitions
        .filter((definition) => definition.at >= from && definition.at < to)
        .map((definition) => definition.key),
    );
    const appended: string[] = [];
    for (let added = true; added;) {
      added = false;
      for (const definition of definitions) {
        if (!wanted.has(definition.key) || carried.has(definition.key))
          continue;
        carried.add(definition.key);
        appended.push(definition.text);
        definition.references.forEach((key) => wanted.add(key));
        added = true;
      }
    }
    return appended.length
      ? { ...chunk, markdown: chunk.markdown + "\n\n" + appended.join("\n\n") }
      : chunk;
  });
}
