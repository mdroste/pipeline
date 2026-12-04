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
const failures = [];
for (const file of walk(root).filter(
  (file) => /\.(tsx|css)$/.test(file) && !file.includes(".test."),
)) {
  const name = relative(root, file).replaceAll("\\", "/");
  const source = readFileSync(file, "utf8");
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
if (failures.length) {
  console.error(failures.join("\n"));
  process.exitCode = 1;
} else
  console.log("UI contracts passed: readable chrome types and shared density.");
