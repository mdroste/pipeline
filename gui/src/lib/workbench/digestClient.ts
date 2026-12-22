import { invoke } from "@tauri-apps/api/core";

/** One project's work over the digest's days. */
export interface DigestProject {
  project: string;
  projectId: string;
  wordsAdded: number;
  notesAccepted: number;
  notes: string[];
  actionItemsCompleted: number;
  actionItems: string[];
  conversations: number;
  conversationTitles: string[];
  codeRuns: number;
  failedRuns: number;
}
export interface Digest {
  days: number;
  since: string;
  projects: DigestProject[];
}

/** The week's work across projects, from the store alone. */
export const digestClient = {
  weekly: (days = 7) => invoke<Digest>("workbench_weekly_digest", { days }),
};
