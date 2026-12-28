export interface PendingSubmission {
  sessionId: string;
  text: string;
  threadId?: string;
  turnId?: string;
  epoch?: number;
  /** Connections lost while this send was waiting for its identity. */
  closedEpochs?: Set<number>;
  /** Found running after its page closed, so no promise reports its outcome. */
  adopted?: boolean;
  /** Its text did not come from the composer, whose draft is left alone. */
  keepDraft?: boolean;
  /** Its text is not shown as a message from the researcher. */
  quiet?: boolean;
}
export interface SubmissionOwner {
  sessionId: string;
  threadId: string | null;
}
/** How a turn ended, kept until its submission can be told. */
export interface TurnEnd {
  status: string;
  reason: string | null;
}
export type FileChanges = ReadonlyMap<string, Record<string, unknown>>;
