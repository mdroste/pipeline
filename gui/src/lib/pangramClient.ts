/** The researcher's Pangram account. The key goes to the backend once and is
 *  never sent back. */
import { invoke } from "@tauri-apps/api/core";

export interface PangramAccount {
  connected: boolean;
  /** Credit left in US dollars; null until read, or when Pangram gave none. */
  credits: number | null;
}

export interface PangramAmount {
  words: number;
  /** In US dollars, at Pangram's list price. */
  cost: number;
  /** The most the review sends under this price. */
  maxWords: number;
}

/** An earlier check of the same document, unchanged since. */
export interface PangramEarlierCheck {
  runId: string;
  checkedAt: string;
  /** Sent, with the result still to be collected. */
  unfinished: boolean;
}

export interface PangramQuote {
  /** Pays for one check. */
  approval: string;
  /** Null when Pipeline can't tell where the main text ends. */
  main: PangramAmount | null;
  whole: PangramAmount;
  /** A scan: the price is the most it can be, not a count. */
  upTo: boolean;
  /** The most a review may cost, from Settings. */
  limit: number | null;
  earlier: PangramEarlierCheck | null;
  earlierWithAppendices: PangramEarlierCheck | null;
}

/** Where Pangram creates keys and sells credits. */
export const PANGRAM_KEYS_URL = "https://www.pangram.com/apikey";

/** "$12.50", or "−$0.40" when more was used than bought. */
export const creditAmount = (credits: number) =>
  `${credits < 0 ? "−" : ""}$${Math.abs(credits).toFixed(2)}`;

export const pangramClient = {
  /** Whether a key is saved. Contacts nobody. */
  account: () => invoke<PangramAccount>("pangram_account"),
  /** Tries the key with Pangram, then saves it. */
  connect: (key: string) => invoke<PangramAccount>("pangram_connect", { key }),
  credits: () => invoke<PangramAccount>("pangram_credits"),
  disconnect: () => invoke<PangramAccount>("pangram_disconnect"),
  /** Counts and prices a document on this computer. */
  quote: (path: string) => invoke<PangramQuote>("pangram_quote", { path }),
  /** The text a check would send. Contacts nobody. */
  text: (path: string, appendices: boolean) =>
    invoke<string>("pangram_text", { path, appendices }),
};
