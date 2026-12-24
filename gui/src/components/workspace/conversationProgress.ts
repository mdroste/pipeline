/** What the open conversation is doing with the message last sent. */
export interface ConversationProgress {
  /** A response is running, or a queued message is on its way. */
  active: boolean;
  /** A message is being handed over and has no response yet. */
  submitting: boolean;
  /** A queued message is going out, so there is no response to stop yet. */
  starting?: boolean;
  stopping?: boolean;
}

/** The names the conversation uses for the models that answer. */
export interface ConversationNames {
  assistant: string;
  /** The display name of the model answering now, for the streaming note. */
  live?: string;
  /** A saved answer's model ID, as the note after its author shows it. */
  model: (id: string) => string;
}
