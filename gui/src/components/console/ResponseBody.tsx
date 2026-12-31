import { memo, useMemo, useState } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import Button from "../../ui/Button";
import Fold from "../../ui/Fold";
import SafeMarkdownLink from "../SafeMarkdownLink";

const PAGE_CHARS = 24_000;
const MAX_JSON_CHARS = 512_000;
const components = {
  a: SafeMarkdownLink,
  img: ({ alt }: { alt?: string }) => (
    <span>{alt ? `[Image: ${alt}]` : "[Image]"}</span>
  ),
};
const plugins = [remarkGfm];
const Markdown = memo(function Markdown({ text }: { text: string }) {
  return (
    <ReactMarkdown remarkPlugins={plugins} components={components} skipHtml>
      {text}
    </ReactMarkdown>
  );
});

function JsonValue({ value, depth = 0 }: { value: unknown; depth?: number }) {
  const [more, setMore] = useState(30);
  if (typeof value === "string") return <PagedText text={value} />;
  if (!value || typeof value !== "object")
    return <code>{JSON.stringify(value)}</code>;
  if (depth >= 6)
    return <p>Deeply nested value. Use Source to inspect the full JSON.</p>;
  const entries = Object.entries(value);
  return (
    <div>
      {entries.slice(0, more).map(([key, child]) => (
        <JsonField
          key={key}
          label={
            Array.isArray(value)
              ? child &&
                typeof child === "object" &&
                "title" in child &&
                typeof child.title === "string"
                ? child.title.slice(0, 120)
                : `Item ${Number(key) + 1}`
              : key.replace(/_/g, " ")
          }
          value={child}
          depth={depth}
        />
      ))}
      {entries.length > more && (
        <Button size="sm" onClick={() => setMore((n) => n + 30)}>
          Show {Math.min(30, entries.length - more)} more fields
        </Button>
      )}
    </div>
  );
}
function JsonField({
  label,
  value,
  depth,
}: {
  label: string;
  value: unknown;
  depth: number;
}) {
  const [open, setOpen] = useState(
    (typeof value !== "object" || value === null) &&
      (typeof value !== "string" || value.length < 4_000),
  );
  return (
    <Fold
      title={`${label}${Array.isArray(value) ? ` (${value.length})` : ""}`}
      open={open}
      onToggle={setOpen}
    >
      {open && <JsonValue value={value} depth={depth + 1} />}
    </Fold>
  );
}

function PagedText({
  text,
  source = false,
  followTail = false,
  onPause,
}: {
  text: string;
  source?: boolean;
  followTail?: boolean;
  onPause?: () => void;
}) {
  // null means "the last page": set while following, so the reader stays on
  // the page it was showing when following stops. A page number is only kept
  // after the reader picks one.
  const [page, setPage] = useState<number | null>(followTail ? null : 0);
  if (followTail && page !== null) setPage(null);
  const pages = Math.max(1, Math.ceil(text.length / PAGE_CHARS));
  const current =
    followTail || page === null ? pages - 1 : Math.min(page, pages - 1);
  const chunk = text.slice(current * PAGE_CHARS, (current + 1) * PAGE_CHARS);
  return (
    <>
      {pages > 1 && (
        <div className="console-output-toolbar">
          <Button
            size="sm"
            disabled={current === 0}
            onClick={() => {
              onPause?.();
              setPage(current - 1);
            }}
          >
            Previous
          </Button>
          <span>
            Page {current + 1} of {pages}
          </span>
          <Button
            size="sm"
            disabled={current + 1 === pages}
            onClick={() => {
              onPause?.();
              setPage(current + 1);
            }}
          >
            Next
          </Button>
        </div>
      )}
      {source ? <pre>{chunk}</pre> : <Markdown text={chunk} />}
    </>
  );
}

/** JSON fields mount lazily; long text renders one bounded page at a time. */
export default memo(function ResponseBody({
  text,
  source,
  journal = false,
  followTail = false,
  onPause,
}: {
  text: string;
  source: boolean;
  journal?: boolean;
  followTail?: boolean;
  onPause?: () => void;
}) {
  const { body, preamble } = useMemo(() => {
    const divider = text.indexOf("\n---\n\n");
    if (
      journal &&
      text.startsWith("> **") &&
      text.includes(" · Producer: `") &&
      divider >= 0
    )
      return {
        preamble: text.slice(0, divider),
        body: text.slice(divider + 6),
      };
    return { body: text, preamble: "" };
  }, [text, journal]);
  const parsed = useMemo(() => {
    if (body.length > MAX_JSON_CHARS) return undefined;
    const candidate = body
      .trim()
      .replace(/^```(?:json)?\s*\n([\s\S]*?)\n```$/, "$1");
    try {
      return JSON.parse(candidate) as unknown;
    } catch {
      return undefined;
    }
  }, [body, text.length]);
  return (
    <>
      {source ? (
        <PagedText
          text={text}
          source
          followTail={followTail}
          onPause={onPause}
        />
      ) : (
        <>
          {preamble && <Markdown text={preamble} />}
          {parsed !== undefined ? (
            <JsonValue value={parsed} />
          ) : (
            <PagedText text={body} followTail={followTail} onPause={onPause} />
          )}
        </>
      )}
    </>
  );
});
