// Splits an answer that is still arriving into blocks that render one by one,
// so a finished block is parsed once and only the open one is parsed again.
// Rendered in order, with a line break between them, the blocks give exactly
// what parsing the whole text gives. Where that cannot hold, the answer stays
// one block.
import { unified } from "unified";
import remarkParse from "remark-parse";
import remarkGfm from "remark-gfm";
import remarkMath from "remark-math";

interface Node {
  type: string;
  position?: { start: { offset?: number }; end: { offset?: number } };
  children?: Node[];
}
const parser = unified().use(remarkParse).use(remarkGfm).use(remarkMath);

// A blank line and then a full line that starts at the margin: the only place
// where a finished block can end.
const CANDIDATE = /\n[ \t\r]*\n(?=[^\s][^\n]*\n)/g;
// A macro defined for the whole answer changes formulas in other blocks.
const SHARED_MACRO = /\\(?:global|[gx]def)(?![A-Za-z])/;

/** Whether the text defines links or footnotes, which other blocks can use. */
const defines = (node: Node): boolean =>
  node.type === "definition" ||
  node.type === "footnoteDefinition" ||
  Boolean(node.children?.some(defines));

/** Where each block after the first starts, if nothing later can join it to the one before. */
function blockStarts(markdown: string, tree: Node): number[] {
  const blocks = tree.children ?? [];
  const starts: number[] = [];
  for (let index = 1; index < blocks.length; index += 1) {
    const offset = blocks[index].position?.start.offset;
    const before = blocks[index - 1].position?.end.offset;
    if (offset === undefined || before === undefined) return starts;
    const line = markdown.lastIndexOf("\n", offset - 1) + 1;
    // While its first line is arriving, "2" can still become the next item of
    // the list above it.
    if (markdown.indexOf("\n", line) < 0) break;
    // Until a blank line, more text can change which `$` and backticks pair up.
    const blank = markdown.lastIndexOf("\n", line - 2) + 1;
    if (blank >= before && !markdown.slice(blank, line).trim())
      starts.push(line);
  }
  return starts;
}

/**
 * Returns a function that takes the text so far and gives its blocks. Finished
 * blocks are remembered, so each call reads only what follows them.
 */
export function createBlockSplitter() {
  let finished: string[] = [];
  let prefix = "";
  /** The last candidate in the open block that was found not to end it. */
  let tried = -1;
  return (markdown: string): string[] => {
    if (!markdown.startsWith(prefix)) {
      finished = [];
      prefix = "";
      tried = -1;
    }
    if (SHARED_MACRO.test(markdown)) return [markdown];
    const open = markdown.slice(prefix.length);
    let candidate = -1;
    for (const match of open.matchAll(CANDIDATE)) candidate = match.index;
    if (candidate <= tried && !open.includes("]:")) return [...finished, open];
    const tree: Node = parser.parse(open);
    if (defines(tree)) return [markdown];
    let from = 0;
    const starts = blockStarts(open, tree);
    for (const start of starts) {
      finished = [...finished, open.slice(from, start)];
      from = start;
    }
    prefix += open.slice(0, from);
    tried = starts.length ? -1 : candidate;
    return [...finished, open.slice(from)];
  };
}
