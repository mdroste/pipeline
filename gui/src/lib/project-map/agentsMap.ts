// A map for assistants: what Pipeline read from the folder, written as a
// short block in AGENTS.md so Claude Code, Codex and Pipeline's own
// conversations start from the same page. Written only on request, and only
// inside its own marked block, so hand-written instructions stay as they are.

import { exhibitFile, exhibitName, producerOf } from "./derive";
import type { ProjectMap } from "./types";

export const AGENTS_FILE = "AGENTS.md";
export const BLOCK_START =
  "<!-- pipeline:project-map start. Pipeline rewrites this block; edit outside it. -->";
export const BLOCK_END = "<!-- pipeline:project-map end -->";
/** The block stays short enough to read whole. */
export const MAX_LINES = 60;

const COMMANDS: Record<string, string> = {
  stata: "stata-mp -b do",
  r: "Rscript",
  python: "python",
  julia: "julia",
};
/** A main script the map did not read is known by its extension. */
const LANGUAGE_OF: Record<string, string> = {
  do: "stata",
  r: "r",
  py: "python",
  jl: "julia",
};

/** The block's Markdown, at most `MAX_LINES` lines. */
export function agentsBlock(map: ProjectMap): string {
  const lines: string[] = ["## Project map", ""];
  if (map.paper) {
    lines.push(
      `- Paper: \`${map.paper.root}\`${map.paper.files.length > 1 ? `, with ${map.paper.files.length - 1} included files` : ""}.`,
    );
    const top = map.sections.filter((section) => section.level === 1);
    if (top.length)
      lines.push(
        `- Sections: ${top
          .map(
            (section) =>
              `${section.number ? `${section.number} ` : ""}${section.title} (\`${section.path}\`)`,
          )
          .slice(0, 12)
          .join("; ")}.`,
      );
  }
  if (map.roles.slides.length)
    lines.push(
      `- Slides: ${map.roles.slides.map((path) => `\`${path}\``).join(", ")}.`,
    );
  if (map.roles.code.length)
    lines.push(
      `- Code: ${map.roles.code.map((role) => `\`${role.path}/\``).join(", ")}.`,
    );
  if (map.roles.data.length)
    lines.push(
      `- Data: ${map.roles.data.map((role) => `\`${role.path}/\``).join(", ")}.`,
    );
  if (map.roles.outputs.length)
    lines.push(
      `- Generated tables and figures: ${map.roles.outputs.map((role) => `\`${role.path}/\``).join(", ")}. Do not edit these by hand; rerun the script that writes them.`,
    );
  lines.push("", "### How to build", "");
  const main = map.roles.mainScript;
  const language = main
    ? (map.scripts.find((script) => script.path === main)?.language ??
      LANGUAGE_OF[main.split(".").pop()?.toLowerCase() ?? ""])
    : undefined;
  const command = COMMANDS[language ?? ""];
  if (main)
    lines.push(
      command
        ? `- Run \`${command} ${main}\` from the project folder to make every table and figure.`
        : `- Run \`${main}\` from the project folder to make every table and figure.`,
    );
  else lines.push("- No main script was found; run each script listed below.");
  const format = map.paper?.format || "tex";
  if (map.paper)
    lines.push(
      format === "word"
        ? `- The paper is the Word document \`${map.paper.root}\`. Pictures in it are copies; insert a figure again after its script writes it.`
        : format === "tex"
          ? `- Build the paper from \`${map.paper.root}\` with LaTeX.`
          : `- Render the paper with \`${format === "quarto" ? `quarto render ${map.paper.root}` : `Rscript -e 'rmarkdown::render("${map.paper.root}")'`}\`. Its code chunks run as it renders.`,
    );
  const rows = map.exhibits
    .map((exhibit) => {
      const producer = producerOf(exhibit);
      const file = exhibitFile(exhibit);
      return producer && file
        ? `| ${exhibitName(exhibit)} | \`${file.path}\` | \`${producer.script}\`:${producer.line} |`
        : null;
    })
    .filter((row): row is string => Boolean(row));
  if (rows.length) {
    lines.push("", "### Which script writes each table and figure", "");
    lines.push("| In the paper | File | Written by |", "| --- | --- | --- |");
    // Leave room for the closing lines.
    const room = MAX_LINES - lines.length - 3;
    lines.push(...rows.slice(0, room));
    if (rows.length > room) lines.push(`| ${rows.length - room} more | | |`);
  }
  // No date: coauthors who write the block from the same files write the
  // same text, so Git has nothing to merge.
  lines.push(
    "",
    "Read by Pipeline from the files. Links come from literal paths in the code.",
  );
  return lines.slice(0, MAX_LINES).join("\n");
}

/**
 * The file with the block put in place: replaced between the markers when
 * they are there, otherwise added at the end. Text outside is unchanged.
 */
export function mergeAgents(existing: string | null, block: string): string {
  const text = existing ?? "";
  const newline = text.includes("\r\n") ? "\r\n" : "\n";
  const marked = [BLOCK_START, ...block.split(/\r?\n/), BLOCK_END].join(
    newline,
  );
  const markers = [...text.matchAll(/^.*$/gm)].filter(
    ([line]) => line === BLOCK_START || line === BLOCK_END,
  );
  if (!markers.length) {
    const gap =
      !text || text.endsWith(newline + newline)
        ? ""
        : text.endsWith(newline)
          ? newline
          : newline + newline;
    return text + gap + marked + newline;
  }
  if (
    markers.length !== 2 ||
    markers[0][0] !== BLOCK_START ||
    markers[1][0] !== BLOCK_END
  )
    throw new Error(
      "AGENTS.md has incomplete or repeated Pipeline map markers. Repair the markers or copy the block instead.",
    );
  return (
    text.slice(0, markers[0].index) +
    marked +
    text.slice(markers[1].index + BLOCK_END.length)
  );
}
