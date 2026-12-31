import { readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const repository = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const root = join(repository, "gui/src");
// PDF reader chrome is being updated independently; retain its existing exception.
// Authored text, code, plots and print units are deliberately outside this check.
const exceptions = new Map([["components/file-workspace/pdf.css", 1]]);
const tinyChrome =
  /text-\[(?:0\.(?:5625|625|6875)rem|(?:9|10|11)px)\]|font-size:\s*(?:0\.(?:5625|625|6875)rem|(?:9|10|11)px)(?=[;\s!])/g;
function walk(directory) {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) =>
    entry.isDirectory()
      ? walk(join(directory, entry.name))
      : [join(directory, entry.name)],
  );
}

// Ratchets for code that bypasses the design system (gui/src/ui/README.md).
// Each count may only fall: lower the number when a migration lands, and
// never raise it to make new code pass. ui/ itself is exempt from all of
// them. A native <select> is still right inside a virtualized table or grid;
// list such files below.
const RATCHET = {
  // <select> outside ui/: use ui/Select.
  nativeSelects: 0,
  // <button> drawn with raw utilities to look like a button: ui/Button.
  handStyledButtons: 1,
  // title= on <button> or <Button>: use ui/Tooltip, Button's tooltip or
  // IconButton. A title stays right only for the full text of a truncated
  // row, which is rarely a button.
  buttonTitles: 11,
  // Tailwind palette colors (bg-gray-200, text-red-600, border-white) in
  // TSX/TS: use the semantic colors (bg-sunken, text-danger, border-line).
  rawPaletteColors: 7,
  // theme("colors.*") in CSS: use the --ui-* tokens.
  cssThemeColors: 3,
  // animate-spin outside ui/, or @keyframes that turn something in a feature
  // stylesheet: use ui/Spinner, or ui/WorkStatus size="row" for a state.
  handMadeSpinners: 0,
  // fixed inset-0 outside ui/: a hand-built modal; use ui/Dialog or ui/Sheet.
  handBuiltOverlays: 2,
  // z-[N] outside ui/: use the z-ui-* stacking scale.
  arbitraryZIndex: 0,
  // <details> outside ui/: use ui/Fold.
  rawDetails: 0,
  // role="tablist" outside ui/: use ui/Tabs.
  handWrittenTabLists: 3,
  // h-N or w-N on <Icon>: inside a button the control sizes its icon; use
  // Icon's size elsewhere.
  iconSizeClasses: 0,
  // !important in CSS outside ui/ and App.css (whose accessibility and
  // print overrides need it): use :where() or a component prop instead.
  cssImportant: 0,
  // <table> without .ui-table (ui/layout.css), except a report's own tables.
  handBuiltTables: 1,
  // <progress> or role="progressbar" outside ui/: use ui/Progress.
  handBuiltProgress: 0,
  // ↗, ▾ or ▸ typed as an icon: use ui/ExternalLink, ui/Fold or an Icon.
  typedIcons: 0,
  // 24px text outside ui/: only a page title is that large, and only through
  // PageHeader's large variant or .ui-workspace-title--large.
  largeTitles: 1,
  // A gray mixed from the text color in feature CSS: use --ui-hover,
  // --ui-hover-strong, --ui-mark or --ui-diff-add. The Dashboard's heat map
  // has the four that are left.
  mixedGrays: 4,
  // text-xs, text-sm, rounded, rounded-lg and the like: use the names of the
  // scale (text-ui-meta, rounded-ui-md).
  plainScaleNames: 0,
  // A bare stacking number, z-10 or z-index: 5: use --ui-z-* or z-ui-*. Inside
  // one component, calc(var(--ui-z-raised) + 1).
  bareStacking: 0,
  // A selector in a feature stylesheet that reaches into a shared control
  // (.my-page .ui-button): pass the control a size or a variant.
  restyledControls: 7,
};
const NATIVE_SELECT_ALLOWED = new Set([
  // "components/example/VirtualGrid.tsx",
]);
// They render the Markdown of a report, which has its own table style.
const TABLE_ALLOWED = new Set([
  "components/ReportViewer.tsx",
  "components/report-viewer/CompactMarkdown.tsx",
]);
// The hidden game draws its own controls and covers the window by itself.
const GAME = "components/FlappyBirdGame.tsx";
// The handle sits between a pane's sticky header and what covers the pane.
const STACKING_ALLOWED = new Set(["components/ResizeHandle.tsx", GAME]);
// Home keeps its color splash and the game draws its own artwork.
const PALETTE_ALLOWED = new Set([
  "components/HomePage.tsx",
  "components/FlappyBirdGame.tsx",
]);
/** Keyframes that end a full turn later, whatever their name. */
const TURNING =
  /@keyframes[^{]*\{(?:[^{}]*\{[^{}]*\})*?[^{}]*\{[^{}]*rotate\(\s*(?:360deg|1turn)/g;
const PALETTE =
  /(?<![\w-])(?:[\w-]+:)*(?:bg|text|border(?:-[trblxy])?|ring|ring-offset|fill|stroke|from|via|to|outline|decoration|divide|placeholder|accent|caret|shadow)-(?:slate|gray|zinc|neutral|stone|red|orange|amber|yellow|lime|green|emerald|teal|cyan|sky|blue|indigo|violet|purple|fuchsia|pink|rose|black|white)(?:-\d{2,3})?(?:\/\d{1,3})?(?![\w-])/g;

/** Each JSX opening tag of `tag`, as source text up to its closing ">". */
function openingTags(source, tag) {
  const tags = [];
  const start = new RegExp(`<${tag}(?=[\\s>/])`, "g");
  for (const match of source.matchAll(start)) {
    let depth = 0;
    let quote = null;
    for (
      let index = match.index + tag.length + 1;
      index < source.length;
      index++
    ) {
      const char = source[index];
      if (quote) {
        if (char === "\\") index++;
        else if (char === quote) quote = null;
      } else if (char === '"' || char === "'" || char === "`") quote = char;
      else if (char === "{") depth++;
      else if (char === "}") depth--;
      else if (char === ">" && depth === 0) {
        tags.push(source.slice(match.index, index + 1));
        break;
      }
    }
  }
  return tags;
}

/** The class names a tag's className attribute can produce (literal parts). */
function classTokens(tag) {
  const at = tag.search(/\bclassName=/);
  if (at < 0) return [];
  const value = tag.slice(at + "className=".length);
  const literals = value.startsWith("{")
    ? (value.match(/(["'`])(?:\\.|(?!\1)[^\\])*\1/g) ?? [])
    : [value.match(/^(["'])(?:\\.|(?!\1)[^\\])*\1/)?.[0] ?? ""];
  return literals
    .join(" ")
    .replace(/\$\{[^}]*\}/g, " ")
    .split(/[\s"'`]+/)
    .filter(Boolean);
}

/** A <button> drawn with raw utilities to look like a button: a radius, a
 * padding and a border or fill, and none of the shared ui- classes. List
 * rows, tabs and menu items rarely have all three. */
function handStyledButton(tag) {
  const tokens = classTokens(tag).map((token) => token.split(":").pop());
  if (tokens.some((token) => token.startsWith("ui-"))) return false;
  const has = (pattern) => tokens.some((token) => pattern.test(token));
  return (
    has(/^rounded(?:-|$)/) &&
    has(/^p[xytrbl]?-/) &&
    has(/^(?:border(?:-|$)|bg-)/)
  );
}

/** Literal class strings in TS/TSX: quoted runs that look like class lists. */
function classStrings(source) {
  return source.match(/(["'`])(?:\\.|(?!\1)[^\\\n])*\1/g) ?? [];
}

const counts = Object.fromEntries(Object.keys(RATCHET).map((key) => [key, 0]));
const perFile = new Map();
const add = (name, key, n) => {
  if (!n) return;
  counts[key] += n;
  const row = perFile.get(name) ?? {};
  row[key] = (row[key] ?? 0) + n;
  perFile.set(name, row);
};
const failures = [];
for (const file of walk(root).filter(
  (file) => /\.(tsx?|css)$/.test(file) && !file.includes(".test."),
)) {
  const name = relative(root, file).replaceAll("\\", "/");
  const source = readFileSync(file, "utf8");
  const inUi = name.startsWith("ui/");
  if (/\.tsx?$/.test(name) && !inUi) {
    if (name.endsWith(".tsx")) {
      if (!NATIVE_SELECT_ALLOWED.has(name))
        add(name, "nativeSelects", openingTags(source, "select").length);
      const buttons = openingTags(source, "button");
      if (name !== GAME)
        add(name, "handStyledButtons", buttons.filter(handStyledButton).length);
      const titled = [...buttons, ...openingTags(source, "Button")].filter(
        (tag) => /\stitle=/.test(tag),
      );
      add(name, "buttonTitles", titled.length);
      add(name, "rawDetails", openingTags(source, "details").length);
      add(
        name,
        "handWrittenTabLists",
        (source.match(/\brole=(?:"tablist"|\{["']tablist["']\})/g) ?? [])
          .length,
      );
      add(
        name,
        "iconSizeClasses",
        openingTags(source, "Icon").filter((tag) =>
          classTokens(tag).some((token) => /^!?[hw]-(?:\d|\[)/.test(token)),
        ).length,
      );
      if (!TABLE_ALLOWED.has(name))
        add(
          name,
          "handBuiltTables",
          openingTags(source, "table").filter(
            (tag) => !classTokens(tag).includes("ui-table"),
          ).length,
        );
      add(
        name,
        "handBuiltProgress",
        (source.match(/<progress\b|role="progressbar"/g) ?? []).length,
      );
      add(name, "typedIcons", (source.match(/[↗▾▸]/g) ?? []).length);
    }
    const strings = classStrings(source).join(" ");
    if (!PALETTE_ALLOWED.has(name)) {
      add(name, "rawPaletteColors", (strings.match(PALETTE) ?? []).length);
      add(
        name,
        "largeTitles",
        (strings.match(/(?<![\w-])text-(?:2xl|ui-page)(?![\w-])/g) ?? [])
          .length,
      );
    }
    add(
      name,
      "handMadeSpinners",
      (strings.match(/\banimate-spin\b/g) ?? []).length,
    );
    if (name !== GAME)
      add(
        name,
        "handBuiltOverlays",
        (
          strings.match(
            /\bfixed\b[^"'`]*\binset-0\b|\binset-0\b[^"'`]*\bfixed\b/g,
          ) ?? []
        ).length,
      );
    add(
      name,
      "plainScaleNames",
      (
        strings.match(
          /(?<![\w-])(?:text-(?:xs|sm|base|lg|xl|2xl|3xl)|rounded(?:-[trbl]{1,2})?-(?:sm|md|lg|xl|2xl|3xl)|rounded(?=["'`]|\s+[a-z]+-))(?![\w-])/g,
        ) ?? []
      ).length,
    );
    if (!STACKING_ALLOWED.has(name))
      add(
        name,
        "bareStacking",
        (strings.match(/(?<![\w-])z-\d+(?![\w-])/g) ?? []).length,
      );
    add(
      name,
      "arbitraryZIndex",
      (strings.match(/(?<![\w-])z-\[/g) ?? []).length,
    );
  }
  if (name.endsWith(".css")) {
    const css = source.replace(/\/\*[\s\S]*?\*\//g, "");
    add(
      name,
      "cssThemeColors",
      (css.match(/theme\(\s*["']colors\./g) ?? []).length,
    );
    if (!inUi && name !== "App.css") {
      add(name, "cssImportant", (css.match(/!important/g) ?? []).length);
      add(name, "handMadeSpinners", (css.match(TURNING) ?? []).length);
      if (/--ui-control-height(?:-sm|-xs)?\s*:/.test(css))
        failures.push(
          `${name}: sets a control height of its own; pass size="sm" or "xs" to the controls instead`,
        );
      add(name, "largeTitles", (css.match(/--ui-text-page\b/g) ?? []).length);
      add(name, "bareStacking", (css.match(/z-index:\s*-?\d/g) ?? []).length);
      add(
        name,
        "restyledControls",
        (
          css.match(
            /[^{}]*\.ui-(?:button|select-trigger|input|segmented|page-header|icon-button|tab|status-dot)\b[^{}]*\{/g,
          ) ?? []
        ).length,
      );
      add(
        name,
        "mixedGrays",
        (css.match(/color-mix\(\s*in srgb,\s*var\(--ui-text\)/g) ?? []).length,
      );
    }
  }
  const matches = [...source.matchAll(tinyChrome)];
  if (matches.length > (exceptions.get(name) ?? 0))
    failures.push(
      `${name}: ${matches.length} tiny chrome sizes; use ui-text-meta or ui-text-label`,
    );
}
// --list prints each file's counts; --list=<key> only that ratchet's files.
const listArg = process.argv.find((arg) => arg.startsWith("--list"));
if (listArg) {
  const only = listArg.split("=")[1];
  for (const [name, row] of [...perFile].sort()) {
    const shown = Object.entries(row).filter(([key]) => !only || key === only);
    if (shown.length)
      console.log(`${name}: ${shown.map(([k, n]) => `${k} ${n}`).join(", ")}`);
  }
}
for (const [key, limit] of Object.entries(RATCHET))
  if (counts[key] > limit)
    failures.push(
      `${key}: ${counts[key]} (ratchet ${limit}); see the comment on RATCHET.${key}, or run with --list=${key}`,
    );
if (failures.length) {
  console.error(failures.join("\n"));
  process.exitCode = 1;
} else {
  console.log(
    "UI contracts passed: readable chrome types, shared density, and " +
      Object.entries(counts)
        .map(([key, n]) => `${key} ${n}`)
        .join(", ") +
      " (within the ratchets).",
  );
  for (const key of Object.keys(RATCHET))
    if (counts[key] < RATCHET[key])
      console.log(`Lower RATCHET.${key} to ${counts[key]}.`);
}
