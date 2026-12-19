// What a key in the message box does: pick a model while `@` suggestions are
// open, drop who the message is for with Backspace at the start, stop the
// running response with Escape, bring back the last message with Up in an
// empty box, then send, or queue while a response runs. One send shortcut
// covers both.
import type { KeyboardEvent } from "react";
import {
  shouldSendMessage,
  type AppPreferences,
} from "../../lib/appPreferences";

export interface ComposerKeyContext {
  /** An input method is composing; WebKit ends it before the Enter. */
  composing: boolean;
  suggestions: number;
  suggested: number;
  onSuggest: (index: number) => void;
  onPickSuggestion: () => void;
  onCloseSuggestions: () => void;
  /** The message is addressed to someone other than the conversation's model. */
  addressed: boolean;
  onClearAddress: () => void;
  sendShortcut: AppPreferences["sendShortcut"];
  /** Sends now. Set only when a message can be sent. */
  onSend?: () => void;
  /** Queues the draft while a response runs. Set only when it can. */
  onQueue?: () => void;
  /** Stops the running response. Set only while Escape should stop it. */
  onStop?: () => void;
  /** Loads the last message into the empty box. Set only when there is one. */
  onRecall?: () => void;
}

const plain = (event: KeyboardEvent<HTMLTextAreaElement>) =>
  !(event.shiftKey || event.metaKey || event.ctrlKey || event.altKey);

export function handleComposerKey(
  event: KeyboardEvent<HTMLTextAreaElement>,
  context: ComposerKeyContext,
) {
  const typing = !(event.nativeEvent.isComposing || context.composing);
  if (context.suggestions && typing) {
    const step =
      event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
    if (step) {
      event.preventDefault();
      context.onSuggest(
        (context.suggested + step + context.suggestions) % context.suggestions,
      );
      return;
    }
    if (event.key === "Enter" || event.key === "Tab") {
      event.preventDefault();
      context.onPickSuggestion();
      return;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      context.onCloseSuggestions();
      return;
    }
  }
  // Backspace at the start removes who the message is for.
  if (
    context.addressed &&
    event.key === "Backspace" &&
    typing &&
    event.currentTarget.selectionStart === 0 &&
    event.currentTarget.selectionEnd === 0
  ) {
    event.preventDefault();
    context.onClearAddress();
    return;
  }
  if (event.key === "Escape" && typing && plain(event) && context.onStop) {
    event.preventDefault();
    event.stopPropagation();
    context.onStop();
    return;
  }
  if (
    event.key === "ArrowUp" &&
    typing &&
    plain(event) &&
    context.onRecall &&
    !event.currentTarget.value
  ) {
    event.preventDefault();
    context.onRecall();
    return;
  }
  const action = context.onSend ?? context.onQueue;
  if (
    action &&
    shouldSendMessage(
      {
        key: event.key,
        shiftKey: event.shiftKey,
        metaKey: event.metaKey,
        ctrlKey: event.ctrlKey,
        altKey: event.altKey,
        isComposing:
          event.nativeEvent.isComposing ||
          event.keyCode === 229 ||
          context.composing,
      },
      context.sendShortcut,
    )
  ) {
    event.preventDefault();
    action();
  }
}
