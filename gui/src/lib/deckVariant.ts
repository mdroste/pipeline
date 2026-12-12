export interface DeckFrame {
  start: number;
  end: number;
  title: string;
  line: number;
}

export function isBeamer(text: string) {
  return /^[ \t]*\\documentclass\s*(?:\[[^\]]*\]\s*)?\{beamer\}/m.test(text);
}

function uncomment(line: string) {
  for (let i = 0; i < line.length; i++) {
    if (line[i] !== "%") continue;
    let j = i;
    while (j && line[j - 1] === "\\") j--;
    if ((i - j) % 2 === 0) return line.slice(0, i);
  }
  return line;
}

/** Only complete, line-delimited environments. Source spans retain original bytes. */
export function deckFrames(source: string): DeckFrame[] {
  if (!isBeamer(source)) throw new Error("Choose a Beamer document.");
  const frames: DeckFrame[] = [];
  let open: Omit<DeckFrame, "end"> | undefined;
  let start = 0;
  let body = false;
  const fail = () => {
    throw new Error(
      "This deck uses frame syntax that the outline cannot safely rearrange. Edit its TeX source directly.",
    );
  };
  for (const [index, raw] of (
    source.match(/[^\n]*\n|[^\n]+$/g) ?? []
  ).entries()) {
    const line = uncomment(raw).trim();
    if (
      /\\(?:begin\{(?:comment|verbatim\*?|lstlisting|minted|semiverbatim)\}|verb\b|iffalse\b|catcode\b)/.test(
        line,
      )
    )
      fail();
    if (/^\\begin\{document\}$/.test(line)) body = true;
    if (body && /\\(?:frame(?:\s*[\[{<]|\s*$)|againframe\b)/.test(line)) fail();
    if (/\\begin\{frame\}/.test(line)) {
      if (
        !body ||
        open ||
        !line.startsWith("\\begin{frame}") ||
        line.includes("\\end{frame}")
      )
        fail();
      const title =
        /^\\begin\{frame\}(?:<[^>]*>)?(?:\[[^\]]*\])?\s*\{([^{}]*)\}/.exec(
          line,
        )?.[1];
      open = { start, title: title || "", line: index + 1 };
    } else if (/\\end\{frame\}/.test(line)) {
      if (!open || line !== "\\end{frame}") fail();
      if (open)
        frames.push({
          ...open,
          title: open.title || "Frame " + (frames.length + 1),
          end: start + raw.length,
        });
      open = undefined;
    } else if (open && !open.title) {
      open.title =
        /^\\frametitle(?:<[^>]*>)?\{([^{}]+)\}/.exec(line)?.[1] ?? "";
    }
    if (line === "\\end{document}") {
      if (open) fail();
      break;
    }
    start += raw.length;
  }
  if (open || !frames.length) fail();
  return frames;
}

export function assembleDeck(
  source: string,
  frames: DeckFrame[],
  order: number[],
  included: ReadonlySet<number>,
) {
  if (
    !included.size ||
    order.length !== frames.length ||
    new Set(order).size !== frames.length ||
    order.some((i) => !frames[i])
  )
    throw new Error("Choose at least one frame.");
  let last = 0;
  let result = "";
  frames.forEach((slot, index) => {
    const original = order[index];
    result += source.slice(last, slot.start);
    if (included.has(original))
      result += source.slice(frames[original].start, frames[original].end);
    last = slot.end;
  });
  return result + source.slice(last);
}
