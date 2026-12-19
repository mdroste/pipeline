// A conversation with no messages yet: where it is, what the assistant can
// use and do, and a few starting points. A starting point fills the message
// box and sends nothing.
import WorkspaceIcon from "../WorkspaceIcon";

/** A source on the conversation, as its chip names it. */
export interface SourceSummary {
  name: string;
  role: string;
}

/** Up to three prompts that fit what the conversation has. */
export function starterPrompts(
  roles: ReadonlySet<string>,
  inProject: boolean,
): string[] {
  const prompts: string[] = [];
  if (roles.has("main")) prompts.push("Summarize the main paper");
  if (roles.has("main") || roles.has("result"))
    prompts.push("Check the regression tables");
  if (roles.has("referee_report"))
    prompts.push("Draft a reply to the referee report");
  if (!prompts.length)
    prompts.push(
      inProject
        ? "Summarize what is in this project"
        : "Help me plan an analysis",
      "Review a paragraph for clarity",
    );
  return prompts.slice(0, 3);
}

const sourceList = (sources: SourceSummary[]) => {
  const names = sources.map((source) => source.name);
  if (names.length <= 2) return names.join(" and ");
  return `${names.slice(0, 2).join(", ")} and ${names.length - 2} more`;
};

export default function ConversationEmptyState({
  started,
  projectName,
  sources,
  roles,
  access,
  onStarter,
  onNewConversation,
}: {
  /** A conversation is open; otherwise none is selected yet. */
  started: boolean;
  projectName?: string | null;
  sources: SourceSummary[];
  /** The roles of the conversation's sources, as saved. */
  roles: ReadonlySet<string>;
  /** What the assistant may do, as the Access selector names it. */
  access?: string;
  onStarter?: (prompt: string) => void;
  onNewConversation?: () => void;
}) {
  const facts = [
    sources.length ? `Using ${sourceList(sources)}` : null,
    access ?? null,
  ].filter(Boolean);
  return (
    <div className="workspace-chat-empty">
      <WorkspaceIcon name="message" size={30} style={{ margin: "0 auto" }} />
      <h2>{started ? "What are you working on?" : "Start a conversation"}</h2>
      {started && projectName && (
        <p className="workspace-chat-empty-project">{projectName}</p>
      )}
      {started && (
        <p>
          {facts.length
            ? `${facts.join(" · ")}.`
            : "Ask a question or add files."}
        </p>
      )}
      {started && onStarter && (
        <div
          role="group"
          className="workspace-starters"
          aria-label="Starting points"
        >
          {starterPrompts(roles, Boolean(projectName)).map((prompt) => (
            <button
              key={prompt}
              type="button"
              className="workspace-starter"
              onClick={() => onStarter(prompt)}
            >
              {prompt}
            </button>
          ))}
        </div>
      )}
      {onNewConversation && (
        <button
          type="button"
          className="ui-page-button primary"
          onClick={onNewConversation}
        >
          New conversation
        </button>
      )}
    </div>
  );
}
