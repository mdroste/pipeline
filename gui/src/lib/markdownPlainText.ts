// Markdown as the plain text a reader sees, for "Copy as plain text": no
// emphasis marks, link syntax or heading hashes. Lists keep their markers,
// tables become tab-separated rows, code stays as written, and math reads as
// text in the same form as a report's table of contents.
import remarkParse from "remark-parse";
import remarkGfm from "remark-gfm";
import remarkMath from "remark-math";
import { unified } from "unified";
import { normalizeMathDelimiters } from "./mathMarkdown";
import { latexToReadableText } from "./mathReadableText";

interface MarkdownNode {
  type: string;
  value?: string;
  alt?: string;
  ordered?: boolean | null;
  start?: number | null;
  /** A loose list item, whose blocks have blank lines between them. */
  spread?: boolean | null;
  children?: MarkdownNode[];
}

function inline(node: MarkdownNode): string {
  switch (node.type) {
    case "inlineMath":
      return latexToReadableText(node.value ?? "");
    case "image":
      return node.alt ?? "";
    case "break":
      return "\n";
    case "html":
    case "footnoteReference":
      return "";
  }
  if (typeof node.value === "string") return node.value;
  return node.children?.map(inline).join("") ?? "";
}

function blocks(nodes: MarkdownNode[] = [], gap = "\n\n"): string {
  return nodes
    .map(block)
    .filter((text) => text.trim())
    .join(gap);
}

function block(node: MarkdownNode): string {
  switch (node.type) {
    case "code":
      return node.value ?? "";
    case "math":
      return latexToReadableText(node.value ?? "");
    case "html":
    case "definition":
    case "thematicBreak":
      return "";
    case "table":
      return (node.children ?? [])
        .map((row) => (row.children ?? []).map(inline).join("\t"))
        .join("\n");
    case "list": {
      const first = node.start ?? 1;
      return (node.children ?? [])
        .map((item, index) => {
          const marker = node.ordered ? `${first + index}. ` : "- ";
          const indent = " ".repeat(marker.length);
          const text = blocks(item.children, item.spread ? "\n\n" : "\n");
          return marker + text.replace(/\n(?=.)/g, `\n${indent}`);
        })
        .join(node.spread ? "\n\n" : "\n");
    }
    case "root":
    case "blockquote":
    case "footnoteDefinition":
      return blocks(node.children);
  }
  return inline(node);
}

export function markdownPlainText(markdown: string): string {
  const processor = unified().use(remarkParse).use(remarkGfm).use(remarkMath);
  const tree = processor.parse(normalizeMathDelimiters(markdown));
  return block(tree as MarkdownNode).trim();
}
