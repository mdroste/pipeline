import { ensureSyntaxTree } from "@codemirror/language";
import type { EditorState, Line, Text } from "@codemirror/state";
import type { Diagnostic } from "@codemirror/lint";
import type { Issue } from "../project-surface/scriptContext";
/** For each line of a do-file: whether its command goes on below it, and
 * whether `;` ends commands from there on. */
function stataLines(doc: Text) {
  let semicolon = false;
  let comment = false;
  let unfinished = false;
  return [...doc.iterLines()].map((text) => {
    const delimiter = comment ? null : text.match(/^\s*#d\w*\s*(;|cr\b)/);
    if (delimiter) {
      semicolon = delimiter[1] === ";";
      unfinished = false;
      return { semicolon, continues: false };
    }
    let code = "";
    let joined = false;
    for (let i = 0; i < text.length; i++) {
      if (comment) {
        const end = text.indexOf("*/", i);
        if (end < 0) break;
        comment = false;
        i = end + 1;
      } else if (text.startsWith("/*", i)) {
        comment = true;
        i++;
      } else if (text.startsWith("//", i) && !/\S/.test(text[i - 1] ?? "")) {
        joined = text[i + 2] === "/";
        break;
      } else {
        const string = text[i] === '"' ? text.indexOf('"', i + 1) : -1;
        const end = string < 0 ? i : string;
        code += text.slice(i, end + 1);
        i = end;
      }
    }
    if (semicolon && code.trim()) unfinished = !/;\s*$/.test(code);
    return {
      semicolon,
      continues: comment || (semicolon ? unfinished : joined),
    };
  });
}

/** The lines of the Python statement at `line`, or the line alone. */
function pythonStatement(state: EditorState, line: Line): [number, number] {
  const { doc } = state;
  if (/^\s*(?:#|$)/.test(line.text)) return [line.number, line.number];
  const at = line.from + line.text.search(/\S/);
  let node = ensureSyntaxTree(state, doc.length, 200)?.resolveInner(at, 1);
  while (node && !/Statement$|Definition$/.test(node.name))
    node = node.parent ?? undefined;
  if (node?.parent?.name === "DecoratedStatement") node = node.parent;
  if (!node) return [line.number, line.number];
  const text = doc.sliceString(node.from, node.to).trimEnd();
  return [
    doc.lineAt(node.from).number,
    doc.lineAt(node.from + text.length).number,
  ];
}

export function blockAt(
  state: EditorState,
  path: string,
  mode: "cell" | "line" | "all",
) {
  const {
    doc,
    selection: { main },
  } = state;
  const python = /\.py$/i.test(path);
  const rows = python ? [] : stataLines(doc);
  const block = (from: number, to: number) => {
    const first = doc.lineAt(from);
    // Python needs the indentation the selection started after.
    const start = /\S/.test(doc.sliceString(first.from, from))
      ? from
      : first.from;
    const code = doc.sliceString(start, to);
    if (!code.trim() || !rows[first.number - 2]?.semicolon)
      return { path, line: first.number, code };
    // Taken out of its file, the block no longer has the line that set the
    // delimiter, and a selection may stop short of the last one.
    const open =
      rows[doc.lineAt(to).number - 1]?.semicolon && !/;\s*$/.test(code);
    return {
      path,
      line: first.number - 1,
      code: "#delimit ;\n" + code + (open ? "\n;" : ""),
    };
  };
  if (mode === "line" && !main.empty) return block(main.from, main.to);
  const current = doc.lineAt(main.head);
  let start = current.number,
    end = current.number;
  if (mode === "line") {
    if (python) [start, end] = pythonStatement(state, current);
    while (rows[start - 2]?.continues) start--;
    while (end < doc.lines && rows[end - 1]?.continues) end++;
  }
  if (mode === "all") {
    start = 1;
    end = doc.lines;
  }
  if (mode === "cell") {
    const marker = python ? /^\s*#\s*%%/ : /^\s*(?:\*|\/\/)\s*%%/;
    const boundary = (line: number) => marker.test(doc.line(line).text);
    while (start > 1 && !boundary(start)) start--;
    if (boundary(start)) start++;
    end = start;
    if (start > doc.lines || boundary(start))
      return { path, code: "", line: start };
    while (end < doc.lines && !boundary(end + 1)) end++;
  }
  return block(doc.line(start).from, doc.line(end).to);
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
