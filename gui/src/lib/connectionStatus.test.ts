import { describe, expect, it } from "vitest";
import type { AccountStatus } from "./chatgptAccountClient";
import {
  chatgptConnectionState,
  connectionPresentation,
  dependencyConnectionState,
} from "./connectionStatus";
import type { DepStatus } from "./settingsTypes";

const dep = (overrides: Partial<DepStatus>): DepStatus => ({
  name: "Claude CLI",
  found: true,
  version: "1.0.0",
  path: "/usr/local/bin/claude",
  required: false,
  hint: "",
  ...overrides,
});

const account = (
  status: AccountStatus["account"]["status"],
  extra: Partial<AccountStatus> = {},
): AccountStatus => ({
  account: {
    status,
    email: null,
    planType: null,
    unsupportedAccountType: null,
    requiresOpenaiAuth: false,
  },
  epoch: 1,
  version: "0.165.0",
  loginInProgress: false,
  ...extra,
});

describe("connection presentation", () => {
  it("gives every state one label and tone", () => {
    expect(
      (
        [
          "connected",
          "sign-in-needed",
          "api-key-needed",
          "confirmation-needed",
          "problem",
          "not-checked",
          "checking",
          "saving",
        ] as const
      ).map((state) => connectionPresentation(state)),
    ).toEqual([
      { tone: "ok", label: "Connected" },
      { tone: "attention", label: "Sign-in needed" },
      { tone: "attention", label: "API key needed" },
      { tone: "attention", label: "Confirmation needed" },
      { tone: "error", label: "Problem" },
      { tone: "idle", label: "Not checked" },
      { tone: "idle", label: "Checking…" },
      { tone: "idle", label: "Saving…" },
    ]);
  });
});

describe("ChatGPT account state", () => {
  it("follows the account and any error reading it", () => {
    expect(chatgptConnectionState(undefined)).toBe("checking");
    expect(chatgptConnectionState(null)).toBe("not-checked");
    expect(chatgptConnectionState(account("chatgpt"))).toBe("connected");
    expect(chatgptConnectionState(account("signedOut"))).toBe("sign-in-needed");
    expect(
      chatgptConnectionState(account("signedOut", { loginInProgress: true })),
    ).toBe("sign-in-needed");
    expect(chatgptConnectionState(account("unsupported"))).toBe("problem");
    expect(
      chatgptConnectionState(account("chatgpt", { error: "Codex stopped" })),
    ).toBe("problem");
    // A sign-in that failed leaves the account in use as it was.
    expect(
      chatgptConnectionState(account("chatgpt", { signInError: "Declined" })),
    ).toBe("connected");
    expect(chatgptConnectionState(account("chatgpt"), "codex not found")).toBe(
      "problem",
    );
  });
});

describe("readiness report state", () => {
  it("separates sign-in, API key, and server problems", () => {
    expect(dependencyConnectionState(undefined)).toBe("not-checked");
    expect(dependencyConnectionState(undefined, true)).toBe("checking");
    expect(
      dependencyConnectionState(dep({ cli_auth_status: "signed_in" })),
    ).toBe("connected");
    expect(
      dependencyConnectionState(dep({ cli_auth_status: "signed_out" })),
    ).toBe("sign-in-needed");
    expect(dependencyConnectionState(dep({ cli_auth_status: "unknown" }))).toBe(
      "not-checked",
    );
    // A signed-in Claude plan waits for its notice; signing in comes first.
    expect(
      dependencyConnectionState(
        dep({ cli_auth_status: "signed_in", plan_notice_needed: true }),
      ),
    ).toBe("confirmation-needed");
    expect(
      dependencyConnectionState(
        dep({ cli_auth_status: "signed_out", plan_notice_needed: true }),
      ),
    ).toBe("sign-in-needed");
    expect(dependencyConnectionState(dep({ found: false }))).toBe(
      "sign-in-needed",
    );
    expect(
      dependencyConnectionState(
        dep({ name: "Google API", found: false, version: "direct API" }),
      ),
    ).toBe("api-key-needed");
    expect(
      dependencyConnectionState(
        dep({ name: "Google API", found: true, version: "direct API" }),
      ),
    ).toBe("connected");
    expect(
      dependencyConnectionState(dep({ name: "Google API", found: false })),
    ).toBe("api-key-needed");
    expect(
      dependencyConnectionState(
        dep({ name: "ChatGPT (reviews)", authenticated: false }),
      ),
    ).toBe("sign-in-needed");
    expect(
      dependencyConnectionState(
        dep({ name: "Local LLM server", found: false }),
      ),
    ).toBe("problem");
  });
});
