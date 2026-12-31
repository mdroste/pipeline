// A conversation with no messages yet, and a few starting points. A starting
// point fills the message box and sends nothing. The sources and the access
// level are in the message box below, so this does not repeat them.
import Button from "../../ui/Button";
import EmptyState from "../../ui/EmptyState";
import WorkspaceIcon from "../WorkspaceIcon";

/** Up to three prompts that fit what the conversation has. */
function starterPrompts(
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

export default function ConversationEmptyState({
  started,
  inProject,
  roles,
  onStarter,
  onNewConversation,
}: {
  /** A conversation is open; otherwise none is selected yet. */
  started: boolean;
  inProject: boolean;
  /** The roles of the conversation's sources, as saved. */
  roles: ReadonlySet<string>;
  onStarter?: (prompt: string) => void;
  /** Set only while no conversation is selected. */
  onNewConversation?: () => void;
}) {
  return (
    <div className="workspace-chat-empty">
      <EmptyState
        icon={<WorkspaceIcon name="message" size={30} />}
        title={started ? "What are you working on?" : "Start a conversation"}
        action={
          onNewConversation ? (
            <Button variant="primary" onClick={onNewConversation}>
              New conversation
            </Button>
          ) : (
            started &&
            onStarter && (
              <div
                role="group"
                className="workspace-starters"
                aria-label="Starting points"
              >
                {starterPrompts(roles, inProject).map((prompt) => (
                  <Button
                    key={prompt}
                    size="sm"
                    onClick={() => onStarter(prompt)}
                  >
                    {prompt}
                  </Button>
                ))}
              </div>
            )
          )
        }
      />
    </div>
  );
}
