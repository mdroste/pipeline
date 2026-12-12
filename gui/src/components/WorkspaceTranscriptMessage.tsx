import { memo, useMemo, useState, type ReactNode } from "react";
import ReactMarkdown, { type Options } from "react-markdown";
import remarkMath from "remark-math";
import remarkGfm from "remark-gfm";
import { streamingMath } from "../lib/streamingMath";
import rehypeKatex from "rehype-katex";
import "katex/dist/katex.min.css";
import {
  fileMarkdownComponents,
  fileMarkdownUrlTransform,
} from "./file-workspace/markdownComponents";
import { MathErrorBoundary } from "./report-viewer/RenderBoundaries";
import WorkspaceMessageActions from "./WorkspaceMessageActions";
import WorkspaceIcon from "./WorkspaceIcon";
import RememberDecision from "./RememberDecision";
import { useRichTextMenu } from "./RichTextMenu";
import type { MessageMenuTarget } from "./MessageMenuItems";
import type { ContextMenuController } from "../ui";
import { keepsNativeMenu } from "../lib/nativeContextMenu";
import { normalizeMathDelimiters } from "../lib/mathMarkdown";
import {
  rehypeValidateMath,
  remarkRepairMath,
  REPORT_KATEX_OPTIONS,
} from "../lib/mathRepair";

// The copy menu uses the same Markdown dependencies. Keep it in this chunk
// so an empty conversation need not evaluate the Markdown or math parsers.
export { default as MessageMenuItems } from "./MessageMenuItems";

type PluggableList = NonNullable<Options["rehypePlugins"]>;

// Module-level plugin lists keep the Markdown options identical between renders.
const REMARK_PLUGINS = [remarkGfm, remarkMath, remarkRepairMath];
const REHYPE_PLUGINS: PluggableList = [
  rehypeValidateMath,
  [rehypeKatex, REPORT_KATEX_OPTIONS],
];
const FALLBACK_REMARK_PLUGINS = [remarkGfm];

/** Markdown, math and file links for one message; parsed again only when its text changes. */
export const TranscriptMarkdown = memo(function TranscriptMarkdown({
  text,
  messageId,
}: {
  text: string;
  /** Keeps this message's footnotes apart from those of other messages. */
  messageId?: string;
}) {
  if (!text) return null;
  // One plain prose line produces exactly a paragraph. Keep all markup,
  // automatic links, math and whitespace-sensitive cases on the parser.
  if (
    /^[a-zA-Z][a-zA-Z0-9 ,.!?'’()-]*$/.test(text) &&
    !text.endsWith(" ") &&
    !/www\./i.test(text)
  )
    return <p>{text}</p>;
  return <RichMessage text={text} messageId={messageId} />;
});

function RichMessage({
  text,
  messageId,
}: {
  text: string;
  messageId?: string;
}) {
  const plugins = useMemo<PluggableList>(
    () => (messageId ? REHYPE_PLUGINS : [rehypeValidateMath, streamingMath()]),
    [messageId],
  );
  const options = useMemo(
    () => (messageId ? { clobberPrefix: `message-${messageId}-` } : undefined),
    [messageId],
  );
  // Assistants write `\\( \\)` as often as `$`. Copy keeps the original text.
  const normalized = useMemo(() => normalizeMathDelimiters(text), [text]);
  return (
    <MathErrorBoundary resetKey={normalized}>
      {(fallback) => (
        <ReactMarkdown
          urlTransform={fileMarkdownUrlTransform}
          remarkPlugins={fallback ? FALLBACK_REMARK_PLUGINS : REMARK_PLUGINS}
          rehypePlugins={fallback ? undefined : plugins}
          remarkRehypeOptions={options}
          components={fileMarkdownComponents}
        >
          {normalized}
        </ReactMarkdown>
      )}
    </MathErrorBoundary>
  );
}

/**
 * One saved transcript message. Memoized so that typing in the composer or a
 * streaming response does not re-render every message in the window.
 */
const TranscriptMessage = memo(function TranscriptMessage({
  id,
  text,
  role,
  selected,
  workspaceId,
  conversationId,
  onMenu,
  onMenuKey,
  note,
  second = false,
  actions,
  onSecondOpinion,
}: {
  id: string;
  text: string;
  role: string;
  selected: boolean;
  /** Follows the author: who a message is for, or what a second model's is. */
  note?: string | null;
  /** Written by the conversation's second model. */
  second?: boolean;
  /** More actions for this message, after Copy. */
  actions?: ReactNode;
  /** Asks the second model about this answer, from the message menu. */
  onSecondOpinion?: (id: string) => void;
  workspaceId?: string;
  conversationId?: string;
  /** The transcript's message menu, shared by every message. */
  onMenu?: ContextMenuController<MessageMenuTarget>["onContextMenu"];
  onMenuKey?: ContextMenuController<MessageMenuTarget>["onMenuKey"];
}) {
  const user = role === "You";
  const richText = useRichTextMenu();
  const remembers = Boolean(workspaceId && conversationId);
  // Rises each time the message menu asks for Remember this decision.
  const [rememberRequest, setRememberRequest] = useState(0);
  const target: MessageMenuTarget = {
    kind: "message",
    text,
    remember: remembers
      ? () => setRememberRequest((count) => count + 1)
      : undefined,
    secondOpinion: onSecondOpinion ? () => onSecondOpinion(id) : undefined,
  };
  return (
    <article
      id={`workspace-message-${id}`}
      tabIndex={-1}
      // Runs after the menus of a table, math, code, link or image inside,
      // and opens only when none of them did.
      onContextMenu={onMenu?.(target)}
      onKeyDown={(event) => {
        if (onMenuKey && !keepsNativeMenu(event.target, null))
          onMenuKey(target, event);
      }}
      aria-label={`${role} message${note ? `, ${note}` : ""}`}
      data-second={second || undefined}
      className={`workspace-message workspace-message--${user ? "user" : "assistant"}${selected ? " ring-2 ring-blue-300 ring-offset-4 dark:ring-offset-neutral-950" : ""}`}
    >
      <div className="workspace-message-author">
        {!user && (
          <span className="workspace-assistant-mark">
            <WorkspaceIcon name="message" size={14} />
          </span>
        )}
        {role}
        {note && <span className="workspace-message-note">· {note}</span>}
      </div>
      <div
        className="workspace-message-body"
        onContextMenu={richText.onContextMenu}
      >
        <TranscriptMarkdown text={text} messageId={id} />
      </div>
      {richText.menu}
      <WorkspaceMessageActions text={text} label={user ? "prompt" : "response"}>
        {actions}
        {workspaceId && conversationId && (
          <RememberDecision
            workspaceId={workspaceId}
            conversationId={conversationId}
            messageId={id}
            text={text}
            openRequest={rememberRequest}
          />
        )}
      </WorkspaceMessageActions>
    </article>
  );
});
export default TranscriptMessage;
