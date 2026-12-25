// Colors source text with highlight.js, in the languages fileLanguages.ts lists.
// It is apart from that list so that a file which only looks up a language's
// name does not load the highlighter.
import hljs from "highlight.js/lib/common";
import latex from "highlight.js/lib/languages/latex";
import stata from "highlight.js/lib/languages/stata";
import julia from "highlight.js/lib/languages/julia";
import matlab from "highlight.js/lib/languages/matlab";
import { FILE_LANGUAGES } from "./fileLanguages";

for (const [name, grammar] of Object.entries({ latex, stata, julia, matlab }))
  hljs.registerLanguage(name, grammar);

export function languageId(name: string): string {
  const lower = name.toLowerCase();
  return (
    FILE_LANGUAGES.find(
      (l) => l.id === lower || (l.aliases as readonly string[]).includes(lower),
    )?.id ?? (hljs.getLanguage(lower) ? lower : "plaintext")
  );
}
export function highlightedSource(
  text: string,
  language: string,
): string | null {
  if (text.length > 200_000 || language === "plaintext") return null;
  try {
    return hljs.highlight(text, {
      language: languageId(language),
      ignoreIllegals: true,
    }).value;
  } catch {
    return null;
  }
}
