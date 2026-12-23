/** The saved result of a Pangram Check (mirrors models/pangram.rs). */
export interface PangramSegment {
  label: "generated" | "assisted" | "human" | "unknown";
  /** "high", "medium" or "low", as Pangram gave it. */
  confidence?: string;
  words: number;
  page?: number;
  score?: number;
}

export interface PangramParagraph {
  chapter?: string;
  /** The nearest heading, which can be a subsection. */
  section?: string;
  page?: number;
  footnote?: boolean;
  pieces: { text: string; segment?: number }[];
}

export interface PangramReport {
  schema_version?: number;
  /** The Pangram model that read the text, such as "4.1". */
  version: string;
  checked_at: string;
  words: number;
  cost_usd: number;
  appendices?: boolean;
  /** Shares from 0 to 1. */
  generated: number;
  assisted: number;
  human: number;
  /** What the labels are drawn on. */
  placement?: "document" | "returned" | "missing";
  segments: PangramSegment[];
  sections: {
    name?: string;
    words: number;
    generated: number;
    assisted: number;
  }[];
  paragraphs: PangramParagraph[];
  /** Parts of the document that weren't sent. */
  unchecked?: string[];
}

/** A share in whole percent. One that is there but rounds to nothing says so. */
export function percent(share: number): string {
  if (share > 0 && share < 0.005) return "<1%";
  if (share < 1 && share > 0.995) return ">99%";
  return `${Math.round(Math.min(1, Math.max(0, share)) * 100)}%`;
}
