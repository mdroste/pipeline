import { describe, expect, it } from "vitest";
import {
  connectionAvailability,
  permitsUsageFallback,
  providerAvailability,
  reviewConnectionId,
} from "./connections";
import type { DepsReport, DepStatus, Settings } from "./settingsTypes";

const settings = {
  claude_access_mode: "subscription",
  claude_plan_notice: 1,
  codex_access_mode: "subscription",
  anthropic_api_key: "",
  openai_api_key: "",
  google_api_key: "",
} as unknown as Settings;

const report = (...deps: Partial<DepStatus>[]) =>
  ({ ready: true, deps }) as unknown as DepsReport;

describe("connectionAvailability", () => {
  it("reads API connections from the saved keys, even before any report", () => {
    expect(connectionAvailability("google-api", settings, null)).toBe(
      "missing",
    );
    expect(
      connectionAvailability(
        "openai-api",
        { ...settings, openai_api_key: "key" },
        null,
      ),
    ).toBe("ready");
  });

  it("does not guess about a subscription before a report exists", () => {
    expect(connectionAvailability("claude", settings, null)).toBe("unknown");
    expect(connectionAvailability("codex", settings, null)).toBe("unknown");
  });

  it("uses Claude's own sign-in state in either access mode", () => {
    const signedIn = report({
      name: "Claude CLI",
      found: true,
      cli_auth_status: "signed_in",
    });
    const signedOut = report({
      name: "Claude CLI",
      found: true,
      cli_auth_status: "signed_out",
    });
    expect(connectionAvailability("claude", settings, signedIn)).toBe("ready");
    expect(connectionAvailability("claude", settings, signedOut)).toBe(
      "missing",
    );

    // With an API key saved, `found` describes the key rather than the CLI.
    const noCli = report({ name: "Claude CLI", found: true });
    expect(
      connectionAvailability(
        "claude",
        { ...settings, claude_access_mode: "api" },
        noCli,
      ),
    ).toBe("missing");
  });

  it("keeps a Claude plan unavailable until its notice is confirmed", () => {
    const signedIn = report({
      name: "Claude CLI",
      found: true,
      cli_auth_status: "signed_in",
    });
    const unconfirmed = { ...settings, claude_plan_notice: 0 };
    expect(connectionAvailability("claude", unconfirmed, signedIn)).toBe(
      "missing",
    );
    // Known from the settings alone, before any report.
    expect(connectionAvailability("claude", unconfirmed, null)).toBe("missing");
    // The notice is about the plan; Console billing and API keys never wait.
    expect(
      connectionAvailability(
        "claude-code-api",
        { ...unconfirmed, claude_access_mode: "code_api" },
        signedIn,
      ),
    ).toBe("ready");
    expect(
      connectionAvailability(
        "anthropic-api",
        { ...unconfirmed, anthropic_api_key: "key" },
        null,
      ),
    ).toBe("ready");
  });

  it("treats an unverified sign-in as unknown, not missing", () => {
    expect(
      connectionAvailability(
        "claude",
        settings,
        report({ name: "Claude CLI", found: true, cli_auth_status: "unknown" }),
      ),
    ).toBe("unknown");
  });

  it("checks the ChatGPT account only while the report describes it", () => {
    const signedOut = report({
      name: "ChatGPT (reviews)",
      found: true,
      authenticated: false,
    });
    expect(connectionAvailability("codex", settings, signedOut)).toBe(
      "missing",
    );
    expect(
      connectionAvailability(
        "codex",
        { ...settings, codex_access_mode: "api" },
        signedOut,
      ),
    ).toBe("unknown");
  });

  it("uses the local server's reachability", () => {
    expect(
      connectionAvailability(
        "local",
        settings,
        report({ name: "Local LLM server", found: false }),
      ),
    ).toBe("missing");
  });
});

describe("providerAvailability", () => {
  it("makes no claim for a caller with no readiness information", () => {
    expect(providerAvailability("antigravity", settings, undefined)).toBe(
      "unknown",
    );
  });

  it("follows the connection Reviews would use", () => {
    expect(
      providerAvailability(
        "claude",
        { ...settings, claude_access_mode: "api" },
        null,
      ),
    ).toBe("missing");
    expect(providerAvailability("antigravity", settings, null)).toBe("missing");
  });
});

it("keeps the three Claude connections separate regardless of saved keys", () => {
  const keyed = { ...settings, anthropic_api_key: "saved-direct-key" };
  expect(reviewConnectionId(keyed, "claude")).toBe("claude");
  expect(
    reviewConnectionId({ ...keyed, claude_access_mode: "code_api" }, "claude"),
  ).toBe("claude-code-api");
  expect(
    reviewConnectionId({ ...keyed, claude_access_mode: "api" }, "claude"),
  ).toBe("anthropic-api");
  const signedIn = report({
    name: "Claude CLI",
    found: true,
    cli_auth_status: "signed_in",
  });
  expect(connectionAvailability("claude-code-api", settings, signedIn)).toBe(
    "unknown",
  );
  expect(
    connectionAvailability(
      "claude-code-api",
      { ...settings, claude_access_mode: "code_api" },
      signedIn,
    ),
  ).toBe("ready");
  expect(
    connectionAvailability(
      "claude",
      { ...settings, claude_access_mode: "code_api" },
      signedIn,
    ),
  ).toBe("unknown");
});

describe("permitsUsageFallback", () => {
  it("never lets a Claude subscription call switch to API billing", () => {
    expect(permitsUsageFallback("claude", "codex")).toBe(true);
    expect(permitsUsageFallback("claude", "google-api")).toBe(false);
    expect(permitsUsageFallback("claude", "openai-api")).toBe(false);
    expect(permitsUsageFallback("claude", "local")).toBe(false);
    expect(permitsUsageFallback("codex", "google-api")).toBe(true);
    expect(permitsUsageFallback("anthropic-api", "local")).toBe(true);
  });
});
