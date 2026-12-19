import { useRef, useState } from "react";
import {
  assistantLabel,
  OPINION_REQUEST,
  passageRequest,
  respondRequest,
  savedSecondModel,
  secondModelChoices,
  secondModelSetting,
  type Recipient,
  type SecondChoice,
  type SecondKind,
} from "../../lib/secondModel";
import {
  providerName,
  type ConversationProvider,
} from "../../lib/workspaceProviders";
import type { ConversationSnapshot } from "../../lib/workbench/sessionTypes";
import type { SecondModelView } from "../../components/workspace/SecondModelControls";
import type { SendOptions } from "./submissionIntents";
import type { DraftDestination } from "./useDraftRecipient";

/**
 * The open conversation's second model: which connection it is, who the next
 * message is for, and the sends that involve it.
 */
export default function useSecondModel({
  sessionId,
  destination,
  snapshot,
  runtime,
  live,
  send,
  sendBoth,
  saveSecondModel,
}: {
  sessionId: string | null;
  destination: DraftDestination;
  snapshot: ConversationSnapshot | null;
  /** The conversation's own connection. */
  runtime: ConversationProvider;
  /** The second model's turn that is running, if one is. */
  live: SecondKind | null;
  send: (options?: SendOptions) => Promise<boolean>;
  sendBoth: (expected: ReturnType<typeof savedSecondModel>) => Promise<boolean>;
  saveSecondModel: (next: SecondChoice | null) => Promise<boolean | undefined>;
}) {
  // Keep the address until acceptance. A completion in a background
  // conversation must never clear another draft's recipient.
  const { address } = destination;
  const recipient = address?.to ?? null;
  const setRecipient = (to: Recipient | null) => {
    if (!sessionId) return;
    destination.change(
      sessionId,
      to
        ? {
            to,
            expected: expected(),
            ...(to === "both" ? { primary: runtime } : {}),
          }
        : null,
    );
  };
  // Keep a failed choice local to the conversation that made it. Choosing
  // from the opinion menu and asking can happen in the same click.
  type Selection = { choice: SecondChoice | null };
  const pending = useRef(new Map<string, Selection>());
  const [choices, setChoices] = useState(new Map<string, Selection>());
  const loaded = Boolean(sessionId) && snapshot?.session.id === sessionId;
  const chosen = sessionId ? choices.get(sessionId) : undefined;
  const setting = loaded
    ? chosen
      ? chosen.choice
      : secondModelSetting({ ...snapshot!.session.overrides, runtime })
    : null;
  const second = setting?.runtime ?? null;
  const expected = () => {
    const saving = sessionId ? pending.current.get(sessionId) : undefined;
    return savedSecondModel(saving ? saving.choice : setting);
  };
  const change = (next: SecondChoice | null) => {
    if (!sessionId) return;
    const selection = { choice: next };
    pending.current.set(sessionId, selection);
    setChoices(new Map(pending.current));
    if (recipient && next) setRecipient(recipient);
    void saveSecondModel(next).then((saved) => {
      if (pending.current.get(sessionId) !== selection) return;
      // On failure require a new choice before sending to this address.
      if (saved) pending.current.delete(sessionId);
      else pending.current.set(sessionId, { choice: null });
      setChoices(new Map(pending.current));
      if (saved && !next) setRecipient(null);
    });
  };
  /** A new connection starts on its automatic model and default thinking. */
  const choose = (next: ConversationProvider) =>
    change({ runtime: next, model: "", effort: "" });
  const target = savedSecondModel(setting);
  // A restored draft must never follow a replacement connection silently.
  const needsChoice =
    address &&
    (!address.expected ||
      address.expected.runtime !== target?.runtime ||
      address.expected.model !== target?.model ||
      address.expected.effort !== target?.effort ||
      (address.to === "both" && address.primary !== runtime));
  const first = assistantLabel(runtime);
  // Two connections of one family keep apart by the second's connection.
  const secondName =
    second &&
    (assistantLabel(second) === first
      ? providerName(second)
      : assistantLabel(second));
  const name = second && !needsChoice ? secondName : null;
  const view: SecondModelView | undefined = loaded
    ? {
        name,
        first,
        choices: secondModelChoices(runtime),
        choose,
        recipient,
        setRecipient,
        askOpinion: (itemId, passage) => {
          const target = expected();
          if (!target) return;
          void send({
            text: passage ? passageRequest(passage) : OPINION_REQUEST,
            second: {
              kind: "opinion",
              expected: target,
              subjectItemId: itemId ?? null,
              ...(passage ? { passage } : {}),
            },
          });
        },
        respond: () => {
          if (name) void send({ text: respondRequest(name) });
        },
        live,
      }
    : undefined;
  /** Sends the composer's message to whoever it is addressed to. */
  const sendMessage = () => {
    if (!address || !sessionId) {
      void send();
      return;
    }
    const target = expected();
    if (!target || needsChoice) return;
    const sent =
      recipient === "both"
        ? sendBoth(target)
        : send({ second: { kind: "reply", expected: target } });
    void sent.then((accepted) => {
      if (!accepted) return;
      destination.change(sessionId, null, address);
    });
  };
  return { second, setting, view, change, sendMessage };
}
