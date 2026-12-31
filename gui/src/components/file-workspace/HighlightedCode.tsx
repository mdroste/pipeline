import { useMemo, useState } from "react";
import { highlightedSource, languageId } from "../../lib/codeHighlight";
import { copyText, copyToClipboard } from "../../lib/clipboard";
import { Button, ContextMenu, MenuItem, useContextMenu } from "../../ui";
import "./files.css";

/** A code block as fenced Markdown, with a fence longer than any inside it. */
export function fencedCode(text: string, language: string) {
  const longest = Math.max(
    2,
    ...[...text.matchAll(/`{3,}/g)].map((match) => match[0].length),
  );
  const fence = "`".repeat(longest + 1);
  const info = language === "plaintext" ? "" : language;
  return `${fence}${info}\n${text}\n${fence}`;
}

export default function HighlightedCode({
  text,
  language = "plaintext",
  copy = false,
}: {
  text: string;
  language?: string;
  /** A code block in Markdown: a Copy button and a right-click menu. */
  copy?: boolean;
}) {
  const html = useMemo(
    () => highlightedSource(text, language),
    [text, language],
  );
  const [status, setStatus] = useState("");
  const menu = useContextMenu<true>();
  // Prose quoted in a report wraps. Text laid out in columns keeps its lines.
  const wrap =
    copy &&
    languageId(language) === "plaintext" &&
    !/\S(?: {2,}|\t)\S|[│├└|]/.test(text);
  return (
    <div
      className={`file-code-block ${wrap ? "file-code-wrap" : ""}`}
      onContextMenu={copy ? menu.onContextMenu(true) : undefined}
    >
      {copy && (
        <div className="file-code-toolbar">
          <span>{languageId(language)}</span>
          <Button
            size="sm"
            variant="quiet"
            onClick={() =>
              void copyToClipboard(text).then((copied) =>
                setStatus(copied ? "Copied" : "Couldn’t copy"),
              )
            }
          >
            {status || "Copy code"}
          </Button>
        </div>
      )}
      <pre>
        {html === null ? (
          <code>{text}</code>
        ) : (
          <code dangerouslySetInnerHTML={{ __html: html }} />
        )}
      </pre>
      {copy && (
        <ContextMenu menu={menu} label="Code block actions">
          <MenuItem onSelect={() => void copyText(text, "code")}>
            Copy code
          </MenuItem>
          <MenuItem
            onSelect={() =>
              void copyText(fencedCode(text, language), "code as Markdown")
            }
          >
            Copy as Markdown
          </MenuItem>
        </ContextMenu>
      )}
    </div>
  );
}
