import { type ApiCheck, type ApiKeyField, savedApiProviders } from "./guide";
import { useCallback, useEffect, useRef, useState } from "react";
import type { AccountStatus } from "../../lib/chatgptAccountClient";
import {
  claudePlanAnswer,
  saveClaudePlanAnswer,
} from "../../lib/claudePlanNotice";
import { settingsClient } from "../../lib/settingsClient";
import useChatgptAccount, {
  type ChatgptAccount,
} from "../settings/useChatgptAccount";
import type { EngineStatus } from "../../lib/engineTypes";
import type { Settings } from "../../lib/settingsTypes";
import { executionClient } from "../../lib/workbench/executionClient";
import type { ToolchainReport } from "../../lib/workbench/toolchains";
import { workbenchErrorMessage } from "../../lib/workbenchError";

export interface ToolchainCheck {
  report: ToolchainReport | null;
  detecting: boolean;
  error: string | null;
}

export interface KeySave {
  field: ApiKeyField;
  pending: boolean;
  error: string | null;
}

/** The answer to the Claude plan notice on its way to Settings. */
export interface PlanSave {
  confirmed: boolean;
  pending: boolean;
  error: string | null;
}

export interface GuideStatus {
  /** Saves the answer to the Claude plan notice; resolves true once saved. */
  answerClaudePlan: (confirmed: boolean) => Promise<boolean>;
  /** The last answer, until it is saved. */
  planSave: PlanSave | null;
  apiCheck: ApiCheck | undefined;
  verifyApiKeys: () => void;
  /** Saves one API key, then verifies the saved keys. An empty value removes it. */
  saveApiKey: (field: ApiKeyField, value: string) => void;
  /** The last key save from the guide, until it succeeds. */
  keySave: (KeySave & { retry: () => void }) | null;
  /** The ChatGPT account, read live while the guide is open. */
  chatgpt: ChatgptAccount;
  /** undefined while loading; null when no status was returned. */
  account: AccountStatus | null | undefined;
  accountError: string | null;
  /** undefined while loading; null when settings could not be read. */
  settings: Settings | null | undefined;
  tools: ToolchainCheck;
  detectTools: () => void;
  /**
   * Whether the Full Parser is installed, from the installer's own engine
   * list; undefined until the PDF reading row has loaded it.
   */
  parserInstalled: boolean | undefined;
  /** The Full Parser was installed and no longer works. */
  parserDamaged: boolean;
  /** Stable, for EnginesPanel's onEngineStatusChange. */
  onEngineStatusChange: (engines: EngineStatus[]) => void;
}

/** EngineSpec id of the Full Parser in engines.rs. */
const FULL_PARSER_ENGINE_ID = "paddleocr-vl-parser";

/**
 * What the guide reads, shared by the Welcome card, every step and the closing
 * summary. The guide changes only the ChatGPT sign-in, API keys and the answer
 * to the Claude plan notice; everything else is read-only. The host owns it,
 * so a visit to the example review keeps the tool check; settings and parser
 * state are read again each time the guide opens, since Settings may have
 * changed them, and the account is read while it is open.
 */
export default function useGuideStatus(open: boolean): GuideStatus {
  const chatgpt = useChatgptAccount({ enabled: open });
  const [settings, setSettings] = useState<Settings | null>();
  const [keySave, setKeySave] = useState<KeySave | null>(null);
  const [planSave, setPlanSave] = useState<PlanSave | null>(null);
  // The value of a failed save, kept only until the retry or the next save.
  const unsaved = useRef("");
  const [tools, setTools] = useState<ToolchainCheck>({
    report: null,
    detecting: false,
    error: null,
  });
  const [parserInstalled, setParserInstalled] = useState<boolean>();
  const [parserDamaged, setParserDamaged] = useState(false);
  const [apiCheck, setApiCheck] = useState<ApiCheck>();
  const generation = useRef(0);
  const mounted = useRef(true);

  const onEngineStatusChange = useCallback((engines: EngineStatus[]) => {
    const parser = engines.find(
      (engine) => engine.id === FULL_PARSER_ENGINE_ID,
    );
    if (!parser) return;
    setParserInstalled(parser.installed);
    setParserDamaged(parser.damaged === true);
  }, []);

  const loadSettings = useCallback(() => {
    const request = ++generation.current;
    setApiCheck(undefined);
    setSettings(undefined);
    setKeySave(null);
    setPlanSave(null);
    unsaved.current = "";
    settingsClient
      .load()
      .then((response) => {
        if (request === generation.current)
          setSettings(response?.settings ?? null);
      })
      .catch(() => {
        if (request === generation.current) setSettings(null);
      });
  }, []);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  // The account reader starts reading by itself when the guide opens.
  useEffect(() => {
    if (!open) return;
    setParserInstalled(undefined);
    loadSettings();
    return () => {
      generation.current += 1;
    };
  }, [open, loadSettings]);

  const verify = useCallback(async (settings: Settings) => {
    const request = generation.current;
    setApiCheck({ checking: true, verified: [], failed: [] });
    const results = await Promise.all(
      savedApiProviders(settings).map(async ({ label, provider }) => {
        try {
          const catalog = await settingsClient.modelCatalog({
            provider,
            refresh: true,
            settings: {
              ...settings,
              claude_access_mode: "api",
              codex_access_mode: "api",
            },
          });
          return {
            label,
            ok:
              catalog.source === "provider_api" &&
              catalog.transport === "api" &&
              !catalog.warning &&
              !catalog.stale &&
              catalog.models.length > 0,
          };
        } catch {
          return { label, ok: false };
        }
      }),
    );
    if (generation.current === request)
      setApiCheck({
        checking: false,
        verified: results
          .filter((result) => result.ok)
          .map((result) => result.label),
        failed: results
          .filter((result) => !result.ok)
          .map((result) => result.label),
      });
  }, []);

  const verifyApiKeys = useCallback(() => {
    if (settings) void verify(settings);
  }, [settings, verify]);

  const saveApiKey = useCallback(
    async (field: ApiKeyField, value: string) => {
      const request = generation.current;
      unsaved.current = value;
      setKeySave({ field, pending: true, error: null });
      try {
        // Only this key changes; Settings' own draft is never sent from here.
        await settingsClient.save({ settings: { [field]: value } });
        const next = (await settingsClient.load())?.settings ?? null;
        if (request !== generation.current) return;
        unsaved.current = "";
        setKeySave(null);
        setSettings(next);
        if (next && savedApiProviders(next).length) void verify(next);
        else setApiCheck(undefined);
      } catch (error) {
        if (request === generation.current)
          setKeySave({
            field,
            pending: false,
            error: workbenchErrorMessage(error),
          });
      }
    },
    [verify],
  );

  const answerClaudePlan = useCallback(async (confirmed: boolean) => {
    const request = generation.current;
    setPlanSave({ confirmed, pending: true, error: null });
    try {
      await saveClaudePlanAnswer(confirmed);
    } catch (error) {
      if (request === generation.current)
        setPlanSave({
          confirmed,
          pending: false,
          error: workbenchErrorMessage(error),
        });
      return false;
    }
    // The answer is saved, so a failed read of the rest doesn't undo it.
    const next = await settingsClient
      .load()
      .then((response) => response?.settings ?? null)
      .catch(() => undefined);
    if (request === generation.current) {
      setSettings((current) =>
        next === undefined
          ? current && { ...current, ...claudePlanAnswer(confirmed) }
          : next,
      );
      setPlanSave(null);
    }
    return true;
  }, []);

  const detectTools = useCallback(() => {
    setTools((current) => ({ ...current, detecting: true, error: null }));
    executionClient
      .detectToolchains(null)
      .then((report) => {
        if (!mounted.current) return;
        setTools(
          report
            ? { report, detecting: false, error: null }
            : (current) => ({
                ...current,
                detecting: false,
                error: "No result was returned.",
              }),
        );
      })
      .catch((caught: unknown) => {
        if (!mounted.current) return;
        setTools((current) => ({
          ...current,
          detecting: false,
          error: workbenchErrorMessage(caught),
        }));
      });
  }, []);

  return {
    answerClaudePlan,
    planSave,
    apiCheck,
    verifyApiKeys,
    saveApiKey,
    keySave: keySave && {
      ...keySave,
      retry: () => void saveApiKey(keySave.field, unsaved.current),
    },
    chatgpt,
    account: chatgpt.status ?? (chatgpt.pollError ? null : undefined),
    accountError: chatgpt.pollError,
    settings,
    tools,
    detectTools,
    parserInstalled,
    parserDamaged,
    onEngineStatusChange,
  };
}
