import { ensureSyntaxTree } from "@codemirror/language";
import type { EditorState } from "@codemirror/state";
import type { Diagnostic } from "@codemirror/lint";
import type { Issue } from "../project-surface/scriptContext";
export function blockAt(
  state: EditorState,
  path: string,
  mode: "cell" | "line" | "all",
) {
  const {
    doc,
    selection: { main },
  } = state;
  const current = doc.lineAt(main.head);
  let start = current.number,
    end = current.number;
  if (mode === "line" && !main.empty)
    return {
      path,
      line: doc.lineAt(main.from).number,
      code: doc.sliceString(main.from, main.to),
    };
  if (mode === "all") {
    start = 1;
    end = doc.lines;
  }
  if (mode === "cell") {
    const marker = /\.py$/i.test(path) ? /^\s*#\s*%%/ : /^\s*(?:\*|\/\/)\s*%%/;
    const boundary = (line: number) => marker.test(doc.line(line).text);
    while (start > 1 && !boundary(start)) start--;
    if (boundary(start)) start++;
    end = start;
    if (start > doc.lines || boundary(start))
      return { path, code: "", line: start };
    while (end < doc.lines && !boundary(end + 1)) end++;
  }
  return {
    path,
    line: start,
    code: doc.sliceString(doc.line(start).from, doc.line(end).to),
  };
}
export function symbols(text: string, stata: boolean) {
  const pattern = stata
    ? /^\s*(?:program\s+(?:define\s+)?(?!drop\b|list\b|dir\b)|(?:local|global|gen(?:erate)?|egen|scalar)\s+)([\w]+)/i
    : /^\s*(?:(?:async\s+)?(?:def|class)\s+([A-Za-z_]\w*)|([A-Za-z_]\w*)\s*=(?!=))/;
  return text
    .split(/\r\n?|\n/)
    .flatMap((row, i) => {
      const match = row.match(pattern);
      return match ? [{ name: match[1] ?? match[2], line: i + 1 }] : [];
    })
    .slice(0, 1000);
}
export function scriptLint(
  state: EditorState,
  stata: boolean,
  issues: Issue[],
): Diagnostic[] {
  const { doc } = state;
  const result: Diagnostic[] = issues
    .filter((i) => i.line <= doc.lines)
    .map((i) => {
      const { from, to } = doc.line(i.line);
      return {
        from,
        to,
        message: i.message,
        severity: i.severity,
        source: "Run",
      };
    });
  if (doc.length > 300000) return result;
  if (!stata) {
    const tree = ensureSyntaxTree(state, doc.length, 50);
    tree?.iterate({
      enter(node) {
        if (result.length >= 100) return false;
        if (node.type.isError)
          result.push({
            from: node.from,
            to: node.to,
            severity: "error",
            message: "Check Python syntax here.",
            source: "Python",
          });
      },
    });
  }
  for (let line = 1; line <= doc.lines && result.length < 100; line++) {
    const { text, from, to } = doc.line(line);
    let message = "";
    if (/^(?: +\t|\t+ )/.test(text))
      message = "Mixed tabs and spaces in indentation.";
    if (stata && /^\s*(?:gen(?:erate)?|replace)\s+\w+\s*==/i.test(text))
      message = "Use a single = to assign a value.";
    if (stata && line === doc.lines && /\/\/\/\s*$/.test(text))
      message = "Continuation at the end of the do-file.";
    if (!stata && /^\s*except\s*:\s*(?:#.*)?$/.test(text))
      message = "A bare except also catches interrupts.";
    if (message) result.push({ from, to, message, severity: "warning" });
  }
  return result;
}

// Small syntax-aware formatting edits keep strings and block structure intact.
export function formatEdits(state: EditorState, stata: boolean) {
  const { doc } = state;
  const edits: { from: number; to?: number; insert: string }[] = [];
  if (!stata) {
    const tree = ensureSyntaxTree(state, doc.length, 100);
    if (!tree) return edits;
    tree.iterate({
      enter(node) {
        if (/String|Comment/.test(node.name)) return false;
        if (
          node.name === "," &&
          /^[^\s)\]}]/.test(doc.sliceString(node.to, node.to + 1))
        )
          edits.push({ from: node.to, insert: " " });
        if (
          node.node.parent?.name === "AssignStatement" &&
          doc.sliceString(node.from, node.to) === "="
        ) {
          if (/\S/.test(doc.sliceString(node.from - 1, node.from)))
            edits.push({ from: node.from, insert: " " });
          if (/\S/.test(doc.sliceString(node.to, node.to + 1)))
            edits.push({ from: node.to, insert: " " });
        }
      },
    });
  }
  for (let n = 1; n <= doc.lines; n++) {
    const { text, from, to } = doc.line(n);
    if (stata) {
      const match = text.match(
        /^\s*(?:gen(?:erate)?|replace|scalar|local)\s+\w+(?==[^=])/i,
      );
      if (match) {
        const pos = from + match[0].length;
        edits.push({ from: pos, insert: " " });
        if (/\S/.test(text[match[0].length + 1]))
          edits.push({ from: pos + 1, insert: " " });
      }
    }
    if (!text.trim() && text.length && stata)
      edits.push({ from, to, insert: "" });
  }
  if (doc.length && !doc.toString().endsWith("\n"))
    edits.push({ from: doc.length, insert: state.lineBreak });
  return edits.sort((a, b) => a.from - b.from);
}
