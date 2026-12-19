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
  handStyledButtons: 7,
  // title= on <button> or <Button>: use ui/Tooltip, Button's tooltip or
  // IconButton. A title stays right only for the full text of a truncated
  // row, which is rarely a button.
  buttonTitles: 14,
  // Tailwind palette colors (bg-gray-200, text-red-600, border-white) in
  // TSX/TS: use the semantic colors (bg-sunken, text-danger, border-line).
  rawPaletteColors: 17,
  // theme("colors.*") in CSS: use the --ui-* tokens.
  cssThemeColors: 3,
  // animate-spin outside ui/: use ui/Spinner.
  handMadeSpinners: 2,
  // fixed inset-0 outside ui/: a hand-built modal; use ui/Dialog or ui/Sheet.
  handBuiltOverlays: 6,
  // z-[N] outside ui/: use the z-ui-* stacking scale.
  arbitraryZIndex: 0,
  // !important in CSS outside ui/ and App.css (whose accessibility and
  // print overrides need it): use :where() or a component prop instead.
  cssImportant: 22,
};
const NATIVE_SELECT_ALLOWED = new Set([
  // "components/example/VirtualGrid.tsx",
]);
// Home keeps its color splash and the game draws its own artwork.
const PALETTE_ALLOWED = new Set([
  "components/HomePage.tsx",
  "components/FlappyBirdGame.tsx",
]);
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
      add(name, "handStyledButtons", buttons.filter(handStyledButton).length);
      const titled = [...buttons, ...openingTags(source, "Button")].filter(
        (tag) => /\stitle=/.test(tag),
      );
      add(name, "buttonTitles", titled.length);
    }
    const strings = classStrings(source).join(" ");
    if (!PALETTE_ALLOWED.has(name))
      add(name, "rawPaletteColors", (strings.match(PALETTE) ?? []).length);
    add(
      name,
      "handMadeSpinners",
      (strings.match(/\banimate-spin\b/g) ?? []).length,
    );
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
    if (!inUi && name !== "App.css")
      add(name, "cssImportant", (css.match(/!important/g) ?? []).length);
  }
  const matches = [...source.matchAll(tinyChrome)];
  if (matches.length > (exceptions.get(name) ?? 0))
    failures.push(
      `${name}: ${matches.length} tiny chrome sizes; use ui-text-meta or ui-text-label`,
    );
  if (
    name === "components/SettingsPage.css" &&
    /--ui-control-height(?:-sm)?:/.test(source)
  )
    failures.push(
      `${name}: keep global control density; use explicit small controls for dense rows`,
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
