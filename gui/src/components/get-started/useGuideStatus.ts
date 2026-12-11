import { type ApiCheck, savedApiProviders } from "./guide";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  chatgptAccountClient,
  type AccountStatus,
} from "../../lib/chatgptAccountClient";
import { settingsClient } from "../../lib/settingsClient";
import type { EngineStatus } from "../../lib/engineTypes";
import type { Settings } from "../../lib/settingsTypes";
import { executionClient } from "../../lib/workbench/executionClient";
import type { ToolchainReport } from "../../lib/workbench/toolchains";
import { workbenchErrorMessage } from "../../lib/workbenchError";

const message = (error: unknown) =>
  error instanceof Error ? error.message : String(error);

export interface ToolchainCheck {
  report: ToolchainReport | null;
  detecting: boolean;
  error: string | null;
}

export interface GuideStatus {
  apiCheck: ApiCheck | undefined;
  verifyApiKeys: () => void;
  /** undefined while loading; null when no status was returned. */
  account: AccountStatus | null | undefined;
  accountError: string | null;
  /** undefined while loading; null when settings could not be read. */
  settings: Settings | null | undefined;
  /** Read the account and settings again, after a visit to Settings. */
  reload: () => void;
  tools: ToolchainCheck;
  detectTools: () => void;
  /**
   * Whether the Full Parser is installed, from the installer's own engine
   * list; undefined until the Reading PDFs step has loaded it.
   */
  parserInstalled: boolean | undefined;
  /** Stable, for EnginesPanel's onEngineStatusChange. */
  onEngineStatusChange: (engines: EngineStatus[]) => void;
}

/** EngineSpec id of the Full Parser in engines.rs. */
export const FULL_PARSER_ENGINE_ID = "paddleocr-vl-parser";

/**
 * What the guide reads, shared by every step and the closing summary. All of
 * it is read-only. The host owns it, so a visit to the example review keeps the
 * tool check; the account, settings and parser state are read again each time
 * the guide opens, since Settings may have changed them.
 */
export default function useGuideStatus(open: boolean): GuideStatus {
  const [account, setAccount] = useState<AccountStatus | null>();
  const [accountError, setAccountError] = useState<string | null>(null);
  const [settings, setSettings] = useState<Settings | null>();
  const [tools, setTools] = useState<ToolchainCheck>({
    report: null,
    detecting: false,
    error: null,
  });
  const [parserInstalled, setParserInstalled] = useState<boolean>();
  const [apiCheck, setApiCheck] = useState<ApiCheck>();
  const generation = useRef(0);
  const mounted = useRef(true);

  const onEngineStatusChange = useCallback((engines: EngineStatus[]) => {
    const parser = engines.find(
      (engine) => engine.id === FULL_PARSER_ENGINE_ID,
    );
    if (parser) setParserInstalled(parser.installed);
  }, []);

  const reload = useCallback(() => {
    const request = ++generation.current;
    setAccountError(null);
    setApiCheck(undefined);
    setSettings(undefined);
    setAccount(undefined);
    chatgptAccountClient
      .status()
      .then((next) => {
        if (request === generation.current) setAccount(next ?? null);
      })
      .catch((error: unknown) => {
        if (request === generation.current) setAccountError(message(error));
      });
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

  useEffect(() => {
    if (!open) return;
    setParserInstalled(undefined);
    reload();
    return () => {
      generation.current += 1;
    };
  }, [open, reload]);

  const verifyApiKeys = useCallback(async () => {
    if (!settings) return;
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
  }, [settings]);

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
    apiCheck,
    verifyApiKeys,
    account,
    accountError,
    settings,
    reload,
    tools,
    detectTools,
    parserInstalled,
    onEngineStatusChange,
  };
}
