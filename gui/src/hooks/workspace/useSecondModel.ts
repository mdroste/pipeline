import { useEffect, useState } from "react";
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
import type { ConversationProvider } from "../../lib/workspaceProviders";
import type { ConversationSnapshot } from "../../lib/workbench/sessionTypes";
import type { SecondModelView } from "../../components/workspace/SecondModelControls";
import type { SendOptions } from "./submissionIntents";

/**
 * The open conversation's second model: which connection it is, who the next
 * message is for, and the sends that involve it.
 */
export default function useSecondModel({
  sessionId,
  snapshot,
  runtime,
  live,
  send,
  sendBoth,
  saveSecondModel,
}: {
  sessionId: string | null;
  snapshot: ConversationSnapshot | null;
  /** The conversation's own connection. */
  runtime: ConversationProvider;
  /** The second model's turn that is running, if one is. */
  live: SecondKind | null;
  send: (options?: SendOptions) => Promise<boolean>;
  sendBoth: () => Promise<void>;
  saveSecondModel: (next: SecondChoice | null) => void;
}) {
  const [recipient, setRecipient] = useState<Recipient | null>(null);
  // A choice shows at once; its save follows, and a send waits for it.
  const [chosen, setChosen] = useState<{
    sessionId: string;
    choice: SecondChoice | null;
  } | null>(null);
  const loaded = Boolean(sessionId) && snapshot?.session.id === sessionId;
  const setting = loaded
    ? secondModelSetting({
        ...snapshot!.session.overrides,
        runtime,
        ...(chosen?.sessionId === sessionId
          ? { secondModel: savedSecondModel(chosen.choice) }
          : {}),
      })
    : null;
  const second = setting?.runtime ?? null;
  useEffect(() => setRecipient(null), [sessionId]);
  const change = (next: SecondChoice | null) => {
    if (!sessionId) return;
    setChosen({ sessionId, choice: next });
    if (!next) setRecipient(null);
    saveSecondModel(next);
  };
  /** A new connection starts on its automatic model and default thinking. */
  const choose = (next: ConversationProvider) =>
    change({ runtime: next, model: "", effort: "" });
  const name = second ? assistantLabel(second) : null;
  const first = assistantLabel(runtime);
  const view: SecondModelView | undefined = loaded
    ? {
        name,
        first,
        choices: secondModelChoices(runtime),
        choose,
        recipient: second ? recipient : null,
        setRecipient,
        askOpinion: (itemId, passage) =>
          void send({
            text: passage ? passageRequest(passage) : OPINION_REQUEST,
            second: {
              kind: "opinion",
              subjectItemId: itemId ?? null,
              ...(passage ? { passage } : {}),
            },
          }),
        respond: () => {
          if (name) void send({ text: respondRequest(name) });
        },
        live,
      }
    : undefined;
  /** Sends the composer's message to whoever it is addressed to. */
  const sendMessage = () => {
    const to = second ? recipient : null;
    setRecipient(null);
    if (to === "both") void sendBoth();
    else void send(to === "second" ? { second: { kind: "reply" } } : undefined);
  };
  return { second, setting, view, change, sendMessage };
}
