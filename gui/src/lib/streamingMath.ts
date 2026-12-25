// The open block of a live message is parsed again on every flush. Reuse only
// KaTeX's expansion of a plain inline formula, under the same macro environment.
// Let the regular plugin handle displays, fences and unusual trees intact.
import rehypeKatex from "rehype-katex";
import type { Root, Element, RootContent } from "hast";
import { REPORT_KATEX_OPTIONS } from "./mathRepair";

type Target = {
  parent: Root | Element;
  index: number;
  node: Element;
  text: string;
};
function collect(parent: Root | Element, targets: Target[]): boolean {
  for (let index = 0; index < parent.children.length; index++) {
    const node = parent.children[index];
    if (node.type !== "element") continue;
    const classes = node.properties.className;
    if (
      Array.isArray(classes) &&
      classes.some(
        (c) =>
          c === "math-inline" || c === "math-display" || c === "language-math",
      )
    ) {
      const child = node.children[0];
      if (
        node.tagName !== "code" ||
        !classes.includes("math-inline") ||
        classes.includes("math-display") ||
        ("tagName" in parent && parent.tagName === "pre") ||
        node.children.length !== 1 ||
        child.type !== "text"
      )
        return false;
      targets.push({ parent, index, node, text: child.value });
    } else if (!collect(node, targets)) return false;
  }
  return true;
}

function weight(node: RootContent): number {
  if (node.type !== "element")
    return 1 + ("value" in node ? node.value.length : 0);
  let n = 1;
  for (const child of node.children) n += weight(child);
  return n;
}

export function streamingMath() {
  const render = rehypeKatex(REPORT_KATEX_OPTIONS);
  const cache = new Map<string, Element>();
  let remaining = 16_384;
  let macros: Record<string, unknown> | undefined;
  const unchanged = () => {
    const live = REPORT_KATEX_OPTIONS.macros ?? {};
    if (!macros || Object.keys(live).length !== Object.keys(macros).length)
      return false;
    for (const name of Object.keys(live))
      if (live[name] !== macros[name]) return false;
    return true;
  };
  const reset = () => {
    macros = { ...REPORT_KATEX_OPTIONS.macros };
    cache.clear();
    remaining = 16_384;
  };
  return (): ReturnType<typeof rehypeKatex> => (tree, file) => {
    const targets: Target[] = [];
    if (!collect(tree, targets)) return render(tree, file);
    if (!unchanged()) reset();
    for (const { parent, index: original, node, text } of targets) {
      const index =
        parent.children[original] === node
          ? original
          : parent.children.indexOf(node);
      const cached = cache.get(text);
      if (cached) {
        parent.children[index] = cached;
        continue;
      }
      const root: Root = { type: "root", children: [node] };
      const errors = file.messages.length;
      render(root, file);
      const first = root.children[0];
      // Inline KaTeX produces one span. Keep unusual outputs verbatim.
      if (root.children.length !== 1 || first.type !== "element") {
        (parent.children as RootContent[]).splice(index, 1, ...root.children);
        reset();
        continue;
      }
      parent.children[index] = first;
      if (!unchanged()) {
        reset();
        continue;
      }
      if (
        file.messages.length !== errors ||
        remaining <= 0 ||
        text.length > 2048
      )
        continue;
      const cost = text.length + weight(first);
      if (cost <= remaining) {
        remaining -= cost;
        cache.set(text, first);
      }
    }
  };
}
