import {
  Fragment,
  memo,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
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
import IconButton from "../ui/IconButton";
import { MessageIcon } from "./workspace/MessageIcons";
import WorkspaceIcon from "./WorkspaceIcon";
import RememberDecision from "./RememberDecision";
import WorkspaceWorkSummary from "./workspace/WorkspaceWorkSummary";
import type { TurnWork } from "../lib/workspaceActivity";
import { useRichTextMenu } from "./RichTextMenu";
import type { MessageMenuTarget } from "./MessageMenuItems";
import type { ContextMenuController } from "../ui";
import { keepsNativeMenu } from "../lib/nativeContextMenu";
import { createBlockSplitter } from "../lib/markdownBlocks";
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

/**
 * Markdown, math and file links for one message; parsed again only when its
 * text changes. Without a `messageId` the message is still arriving.
 */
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
  // Assistants write `\\( \\)` as often as `$`. Copy keeps the original text.
  const markdown = normalizeMathDelimiters(text);
  return messageId ? (
    <SavedMarkdown markdown={markdown} messageId={messageId} />
  ) : (
    <LiveMarkdown markdown={markdown} />
  );
});

const RenderedMarkdown = memo(function RenderedMarkdown({
  markdown,
  plugins,
  options,
}: {
  markdown: string;
  /** Absent once a formula has failed to draw; the text is then shown without math. */
  plugins?: PluggableList;
  options?: Options["remarkRehypeOptions"];
}) {
  return (
    <ReactMarkdown
      urlTransform={fileMarkdownUrlTransform}
      remarkPlugins={plugins ? REMARK_PLUGINS : FALLBACK_REMARK_PLUGINS}
      rehypePlugins={plugins}
      remarkRehypeOptions={options}
      components={fileMarkdownComponents}
    >
      {markdown}
    </ReactMarkdown>
  );
});

function SavedMarkdown({
  markdown,
  messageId,
}: {
  markdown: string;
  messageId: string;
}) {
  const options = useMemo(
    () => ({ clobberPrefix: `message-${messageId}-` }),
    [messageId],
  );
  return (
    <MathErrorBoundary resetKey={markdown}>
      {(fallback) => (
        <RenderedMarkdown
          markdown={markdown}
          plugins={fallback ? undefined : REHYPE_PLUGINS}
          options={options}
        />
      )}
    </MathErrorBoundary>
  );
}

/** An answer still arriving. Its finished blocks keep what they rendered. */
function LiveMarkdown({ markdown }: { markdown: string }) {
  const [split] = useState(createBlockSplitter);
  const [plugins] = useState<PluggableList>(() => [
    rehypeValidateMath,
    streamingMath(),
  ]);
  const blocks = useMemo(() => split(markdown), [split, markdown]);
  return (
    <MathErrorBoundary resetKey={markdown}>
      {(fallback) =>
        fallback ? (
          <RenderedMarkdown markdown={markdown} />
        ) : (
          blocks.map((block, index) => (
            <Fragment key={index}>
              {index > 0 && "\n"}
              <RenderedMarkdown markdown={block} plugins={plugins} />
            </Fragment>
          ))
        )
      }
    </MathErrorBoundary>
  );
}

/**
 * One saved transcript message. Memoized so that typing in the composer or a
 * streaming response does not re-render every message in the window. Its
 * actions appear on hover or focus, and always under the latest answer.
 */
const TranscriptMessage = memo(function TranscriptMessage({
  id,
  text,
  role,
  selected,
  workspaceId,
  conversationId,
  conversationTitle,
  onMenu,
  onMenuKey,
  note,
  second = false,
  latest = false,
  actions,
  onQuote,
  onEdit,
  onSecondOpinion,
  work,
}: {
  id: string;
  text: string;
  role: string;
  selected: boolean;
  /** Follows the author: the model, who a message is for, or what a second model's is. */
  note?: string | null;
  /** Written by the conversation's second model. */
  second?: boolean;
  /** The newest answer, whose actions stay in view. */
  latest?: boolean;
  /** More actions for this answer, after Quote. */
  actions?: ReactNode;
  /** Puts the message into the message box as a quote. */
  onQuote?: (text: string) => void;
  /** Loads this prompt into the message box to send again. */
  onEdit?: (text: string) => void;
  /** Asks the second model about this answer, from the message menu. */
  onSecondOpinion?: (id: string) => void;
  /** What the assistant did to write this answer, folded above its text. */
  work?: TurnWork;
  workspaceId?: string;
  conversationId?: string;
  /** Names the conversation in a remembered decision's note. */
  conversationTitle?: string;
  /** The transcript's message menu, shared by every message. */
  onMenu?: ContextMenuController<MessageMenuTarget>["onContextMenu"];
  onMenuKey?: ContextMenuController<MessageMenuTarget>["onMenuKey"];
}) {
  const user = role === "You";
  const richText = useRichTextMenu();
  const remembers = Boolean(workspaceId && conversationId) && !user;
  // Rises each time a menu asks for Remember this decision.
  const [rememberRequest, setRememberRequest] = useState(0);
  const remember = remembers
    ? () => setRememberRequest((count) => count + 1)
    : undefined;
  const more = useRef<HTMLButtonElement>(null);
  const target: MessageMenuTarget = {
    kind: "message",
    text,
    remember,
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
      data-latest={latest || undefined}
      data-selected={selected || undefined}
      className={`workspace-message workspace-message--${user ? "user" : "assistant"}`}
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
      {work && <WorkspaceWorkSummary work={work} />}
      <div
        className="workspace-message-body"
        onContextMenu={richText.onContextMenu}
      >
        <TranscriptMarkdown text={text} messageId={id} />
      </div>
      {richText.menu}
      <WorkspaceMessageActions
        text={text}
        kind={user ? "message" : "answer"}
        onQuote={onQuote}
        onRemember={remember}
        moreRef={more}
        form={
          remembers && (
            <RememberDecision
              workspaceId={workspaceId!}
              conversationTitle={conversationTitle}
              text={text}
              openRequest={rememberRequest}
              returnFocusRef={more}
            />
          )
        }
      >
        {onEdit && (
          <IconButton
            label="Edit and send again"
            size="sm"
            onClick={() => onEdit(text)}
          >
            <MessageIcon name="edit" />
          </IconButton>
        )}
        {actions}
      </WorkspaceMessageActions>
    </article>
  );
});
export default TranscriptMessage;
