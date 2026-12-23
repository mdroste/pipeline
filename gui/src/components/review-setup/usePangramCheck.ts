// What New review needs for a Pangram Check: a connected account, the word
// count and its price, and which text to check. The price comes with an
// approval that pays for one check; it travels with the review's other
// choices, so what starts is what was shown.
import { useCallback, useEffect, useState } from "react";
import {
  creditAmount,
  pangramClient,
  type PangramAccount,
  type PangramAmount,
  type PangramQuote,
} from "../../lib/pangramClient";
import type { RunModelOverrides } from "../../lib/reviewModelTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";

export type PangramText = "main" | "whole";

export interface PangramCheckSetup {
  account: PangramAccount | null;
  quote: PangramQuote | null;
  text: PangramText;
  setText: (text: PangramText) => void;
  /** The chosen text's count and price. */
  amount: PangramAmount | null;
  /** Why the check can't start, and what the message's link does. */
  reason: { text: string; fix?: "connect" | "credits" | "limits" } | null;
  /** An earlier check of the same, unchanged document. */
  earlier: PangramQuote["earlier"];
  onConnected: (account: PangramAccount) => void;
}

function sameApproval(
  a: RunModelOverrides["pangram"],
  b: RunModelOverrides["pangram"],
) {
  return (
    a?.approval === b?.approval &&
    a?.max_words === b?.max_words &&
    a?.appendices === b?.appendices
  );
}

export function usePangramCheck({
  active,
  path,
  batch,
  value,
  onChange,
}: {
  /** The chosen workflow is Pangram Check. */
  active: boolean;
  path: string | null;
  batch: boolean;
  value: RunModelOverrides | null;
  onChange: (value: RunModelOverrides | null) => void;
}): PangramCheckSetup {
  const [account, setAccount] = useState<PangramAccount | null>(null);
  const [accountError, setAccountError] = useState<string | null>(null);
  const [read, setRead] = useState<{
    path: string;
    quote?: PangramQuote;
    error?: string;
  } | null>(null);
  const [choice, setText] = useState<PangramText>("main");

  useEffect(() => {
    if (!active) return;
    let live = true;
    setAccountError(null);
    pangramClient
      .account()
      .then((saved) => {
        if (!live) return;
        setAccount(saved);
        // The balance only informs: without it the check can still start.
        if (saved.connected)
          pangramClient.credits().then(
            (next) => live && setAccount(next),
            () => {},
          );
      })
      .catch((error) => live && setAccountError(workbenchErrorMessage(error)));
    return () => {
      live = false;
    };
  }, [active]);

  const counting = active && !batch ? path : null;
  useEffect(() => {
    if (!counting) return;
    let live = true;
    setRead(null);
    pangramClient.quote(counting).then(
      (quote) => live && setRead({ path: counting, quote }),
      (error) =>
        live &&
        setRead({ path: counting, error: workbenchErrorMessage(error) }),
    );
    return () => {
      live = false;
    };
  }, [counting]);

  const quote = (read?.path === counting && read?.quote) || null;
  const text: PangramText = quote && !quote.main ? "whole" : choice;
  const amount = quote ? (text === "main" ? quote.main : quote.whole) : null;
  const approval =
    active && quote && amount
      ? {
          approval: quote.approval,
          max_words: amount.maxWords,
          appendices: text === "whole",
        }
      : undefined;
  useEffect(() => {
    if (sameApproval(value?.pangram, approval)) return;
    const { pangram: _old, ...rest } = value ?? {
      agents: [],
      model_overrides: {},
      effort_overrides: {},
    };
    onChange(approval ? { ...rest, pangram: approval } : rest);
  });

  const reason = ((): PangramCheckSetup["reason"] => {
    if (!active) return null;
    if (batch) return { text: "Pangram Check takes one document at a time." };
    if (accountError) return { text: accountError, fix: "connect" };
    if (!account) return { text: "Checking your Pangram account…" };
    if (!account.connected)
      return { text: "Connect Pangram to start.", fix: "connect" };
    if (!path) return null;
    if (read?.error) return { text: read.error };
    if (!quote || !amount) return { text: "Counting words…" };
    if (quote.limit !== null && amount.cost > quote.limit)
      return {
        text: `Costs more than your ${creditAmount(quote.limit)} limit for a review.`,
        fix: "limits",
      };
    // A scan's price is the most it can be, so it may still fit.
    if (
      account.credits !== null &&
      !quote.upTo &&
      account.credits < amount.cost
    )
      return {
        text: `${creditAmount(account.credits)} left. Add credits to start.`,
        fix: "credits",
      };
    if (!sameApproval(value?.pangram, approval))
      return { text: "Counting words…" };
    return null;
  })();

  return {
    account,
    quote,
    text,
    setText,
    amount,
    reason,
    earlier: quote
      ? text === "main"
        ? quote.earlier
        : quote.earlierWithAppendices
      : null,
    onConnected: useCallback((next) => {
      setAccount(next);
      setAccountError(null);
    }, []),
  };
}
