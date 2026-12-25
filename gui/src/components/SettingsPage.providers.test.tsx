import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { chooseOption, selectValue } from "../test/selectHelpers";
import SettingsPageComponent from "./SettingsPage";
import type { ComponentProps } from "react";
// Existing Review behavior tests enter Reviews explicitly after the navigation redesign.
const SettingsPage = (props: ComponentProps<typeof SettingsPageComponent>) => (
  <SettingsPageComponent initialSection="workflow" {...props} />
);
import { makeSettings, catalog } from "../test/settingsFixtures";
import {
  CLAUDE_PLAN_RULES_URL,
  CLAUDE_PLAN_STATEMENT,
} from "../lib/claudePlanNotice";
import type { EngineStatus } from "../lib/engineTypes";
import type { Settings } from "../lib/settingsTypes";

const invoke = vi.hoisted(() => vi.fn());
const openUrl = vi.hoisted(() => vi.fn());
const confirmDialog = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/plugin-shell", () => ({ open: openUrl }));
vi.mock("./DialogService", () => ({ confirmDialog, notify: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(() => Promise.resolve(() => {})),
}));

import { mockSettingsLoad } from "../test/settingsPageFixtures";

const mockLoad = (
  settings: Settings,
  warnings: string[] = [],
  engines: EngineStatus[] = [],
) => mockSettingsLoad(invoke, settings, warnings, engines);

describe("SettingsPage providers", () => {
  beforeEach(() => {
    localStorage.clear();
    invoke.mockReset();
    confirmDialog.mockReset();
    openUrl.mockReset();
    openUrl.mockResolvedValue(undefined);
  });

  it("defaults to managed sign-in and keeps legacy activation in advanced settings", async () => {
    mockLoad(makeSettings());
    const user = userEvent.setup();
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
        initialSection="providers"
      />,
    );
    expect(
      await screen.findByRole("button", { name: "Continue with ChatGPT" }),
    ).toBeVisible();
    const selector = screen.getByRole("combobox", {
      name: "Reviews connection",
      hidden: true,
    });
    expect(selectValue(selector)).toBe("app_server");
    expect(selector).toHaveTextContent("Standard (recommended)");
    expect(selector).not.toBeVisible();
    expect(selector.closest("details")).not.toHaveAttribute("open");
    expect(screen.queryByText(/Run.*codex login/)).not.toBeInTheDocument();

    await user.click(screen.getByText("Advanced connection settings"));
    expect(selector).toBeVisible();
    await chooseOption(user, selector, "Terminal sign-in (older)");
    expect(
      screen.getByRole("group", { name: "ChatGPT account" }),
    ).toBeInTheDocument();
    expect(screen.getByText("codex login")).toBeVisible();
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("save_settings", {
        settings: expect.objectContaining({
          codex_backend: "legacy_cli",
          codex_backend_preference_version: 1,
        }),
      }),
    );

    await chooseOption(user, selector, "Standard (recommended)");
    expect(
      await screen.findByRole("group", { name: "ChatGPT account" }),
    ).toBeVisible();
    expect(screen.queryByText("codex login")).not.toBeInTheDocument();
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("save_settings", {
        settings: expect.objectContaining({
          codex_backend: "app_server",
        }),
      }),
    );
  });

  it("preserves an explicit advanced legacy choice without starting App Server", async () => {
    mockLoad({
      ...makeSettings(),
      codex_backend: "legacy_cli",
      codex_backend_preference_version: 1,
    });
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
        initialSection="providers"
      />,
    );
    expect((await screen.findAllByText("Not checked"))[0]).toBeVisible();
    expect(
      selectValue(
        screen.getByRole("combobox", {
          name: "Reviews connection",
          hidden: true,
        }),
      ),
    ).toBe("legacy_cli");
    expect(invoke).not.toHaveBeenCalledWith("workflow_codex_status");
  });

  it("refreshes dependency readiness when the ChatGPT account for reviews changes", async () => {
    const settings = {
      ...makeSettings(),
      codex_backend: "app_server" as const,
    };
    let signedIn = false;
    mockLoad(settings);
    const load = invoke.getMockImplementation()!;
    invoke.mockImplementation((cmd: string, args: unknown) => {
      if (cmd === "workflow_codex_status" || cmd === "chatgpt_account_status")
        return Promise.resolve({
          account: {
            status: signedIn ? "chatgpt" : "signedOut",
            email: null,
            planType: null,
          },
          version: "0.153.4",
          epoch: 1,
          loginInProgress: false,
          unresolvedAttempts: [],
        });
      if (cmd === "get_model_catalog")
        return Promise.resolve(catalog("codex", "cli", "0.153.4"));
      return load(cmd, args);
    });
    const onSystemChange = vi.fn();
    const user = userEvent.setup();
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
        initialSection="providers"
        onSystemChange={onSystemChange}
      />,
    );
    await waitFor(() => expect(onSystemChange).toHaveBeenCalledTimes(1));
    // The OpenAI card's pill follows the same ChatGPT account reader.
    const openai = () =>
      document.getElementById("openai-provider")!.querySelector("header")!;
    expect(within(openai()).getByText("Sign-in needed")).toHaveClass(
      "ui-status--attention",
    );
    signedIn = true;
    const connection = screen.getByRole("group", {
      name: "ChatGPT account",
    });
    await user.click(
      within(connection).getByRole("button", { name: "More account actions" }),
    );
    await user.click(screen.getByRole("menuitem", { name: "Refresh" }));
    await waitFor(() => expect(onSystemChange).toHaveBeenCalledTimes(2));
    expect(screen.getByText("Signed in")).toBeVisible();
    expect(within(openai()).getByText("Connected")).toHaveClass(
      "ui-status--ok",
    );
    expect(
      invoke.mock.calls.some(
        ([cmd]) => cmd === "workbench_save_title_preferences",
      ),
    ).toBe(false);
  });

  it("shows one ChatGPT sign-in for Conversations and Reviews", async () => {
    mockLoad(makeSettings());
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
        initialSection="providers"
      />,
    );
    await screen.findByRole("heading", { name: "Models" });
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("chatgpt_account_status"),
    );
    expect(
      screen.getAllByRole("button", { name: "Continue with ChatGPT" }),
    ).toHaveLength(1);
    expect(
      screen.queryByRole("button", { name: "Sign in with ChatGPT" }),
    ).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Continue with ChatGPT" }),
    ).toBeVisible();
    expect(screen.queryByLabelText("Title model")).not.toBeInTheDocument();
    expect(invoke).not.toHaveBeenCalledWith("save_settings", expect.anything());
  });

  it("opens the Workspace sign-in disclosure from an existing Workspace shortcut", async () => {
    mockLoad(makeSettings());
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
        initialSection="workspace"
      />,
    );
    expect(
      await screen.findByRole("heading", { name: "Models" }),
    ).toBeVisible();
    await waitFor(() =>
      expect(document.getElementById("workspace-provider")).toBeVisible(),
    );
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("chatgpt_account_status"),
    );
    expect(
      within(
        screen.getByRole("navigation", { name: "Settings categories" }),
      ).getByRole("button", { name: "Models" }),
    ).toHaveAttribute("aria-current", "page");
  });

  it("groups provider credentials, access modes, and local endpoints together", async () => {
    const user = userEvent.setup();
    mockLoad(makeSettings());
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );

    await user.click(
      within(
        await screen.findByRole("navigation", { name: "Settings categories" }),
      ).getByRole("button", { name: "Models" }),
    );
    expect(screen.getByRole("heading", { name: "Models" })).toBeVisible();
    expect(screen.queryByLabelText("Claude API key")).not.toBeInTheDocument();
    expect(screen.queryByLabelText("OpenAI API key")).not.toBeInTheDocument();
    expect(screen.getByLabelText("Gemini API key")).toBeVisible();
    expect(screen.getByLabelText("Local API key")).toBeVisible();
    const connection = screen.getByLabelText("Anthropic connection");
    expect(selectValue(connection)).toBe("claude");
    await chooseOption(user, connection, /^Claude Code · Console billing/);
    expect(selectValue(connection)).toBe("claude-code-api");
    expect(screen.getByText("claude auth login --console")).toBeVisible();
    expect(screen.queryByLabelText("Claude API key")).not.toBeInTheDocument();
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("save_settings", {
        settings: expect.objectContaining({ claude_access_mode: "code_api" }),
      }),
    );
    await chooseOption(user, connection, /^Direct API · API key/);
    expect(selectValue(connection)).toBe("anthropic-api");
    expect(screen.getByLabelText("Claude API key")).toBeVisible();
  });

  it("keeps the Claude plan notice on the Anthropic card and saves the answer", async () => {
    const user = userEvent.setup();
    mockLoad({ ...makeSettings(), claude_plan_notice: 0 });
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );
    await user.click(
      within(
        await screen.findByRole("navigation", { name: "Settings categories" }),
      ).getByRole("button", { name: "Models" }),
    );
    const notice = screen.getByRole("checkbox", {
      name: CLAUDE_PLAN_STATEMENT,
    });
    expect(notice).not.toBeChecked();
    expect(
      screen.getByRole("link", { name: "Anthropic’s rules" }),
    ).toBeVisible();
    await user.click(notice);
    expect(notice).toBeChecked();
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("save_settings", {
        settings: { claude_plan_notice: 1 },
      }),
    );
    await user.click(screen.getByRole("link", { name: "Anthropic’s rules" }));
    expect(openUrl).toHaveBeenCalledWith(CLAUDE_PLAN_RULES_URL);

    // A conversation can use a Claude plan whichever connection reviews use,
    // so the box stays for the other two.
    const connection = screen.getByLabelText("Anthropic connection");
    await chooseOption(user, connection, /^Claude Code · Console billing/);
    expect(
      screen.getByRole("checkbox", { name: CLAUDE_PLAN_STATEMENT }),
    ).toBeChecked();
    await chooseOption(user, connection, /^Direct API · API key/);
    expect(
      screen.getByRole("checkbox", { name: CLAUDE_PLAN_STATEMENT }),
    ).toBeChecked();
  });

  it("presents Google as Gemini with API-only access", async () => {
    const user = userEvent.setup();
    // The fixture's legacy "subscription" value must render as API.
    mockLoad(makeSettings());
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );

    await user.click(
      within(
        await screen.findByRole("navigation", { name: "Settings categories" }),
      ).getByRole("button", { name: "Models" }),
    );
    expect(
      screen.queryByRole("radiogroup", { name: "Gemini connection mode" }),
    ).not.toBeInTheDocument();
    expect(screen.getByLabelText("Gemini API key")).toBeVisible();
    expect(screen.getByText(/Gemini uses the Google API key/)).toBeVisible();
  });

  it("lists discovered models without stable role options", async () => {
    invoke.mockImplementation((cmd: string, args?: { provider?: string }) => {
      if (cmd === "list_engines") return Promise.resolve([]);
      if (cmd === "get_settings") {
        return Promise.resolve({
          settings: {
            ...makeSettings(),
            default_orientation_agent: "claude",
            default_parallel_agents: ["claude"],
            default_merge_agent: "claude",
            default_sequential_agent: "claude",
          },
          warnings: [],
        });
      }
      if (cmd === "get_model_catalog") {
        const result = catalog(args?.provider ?? "local", "cli", "live");
        if (args?.provider === "claude") {
          result.roles = [
            {
              id: "balanced",
              label: "Balanced",
              description: "Stable balanced role",
              model: "claude-live",
            },
          ];
          result.models = [
            {
              id: "claude-live",
              display_name: "Claude Live",
              description: "Discovered model",
              is_default: false,
              supported_efforts: [],
              capabilities: [],
              deprecated: false,
            },
          ];
        }
        return Promise.resolve(result);
      }
      return Promise.resolve();
    });

    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );

    await userEvent.click(
      await screen.findByRole("button", { name: "Reviews" }),
    );
    await screen.findByRole("heading", { name: "Review models" });
    for (const label of [
      "Reading the document",
      "Specialist reviewers",
      "Combining reviewer findings",
      "Follow-up steps",
    ])
      await userEvent.click(screen.getAllByText(label)[0]);
    for (const label of [
      "Reading the document",
      "Specialist reviewers",
      "Combining reviewer findings",
      "Follow-up steps",
    ]) {
      const picker = screen.getByRole("combobox", {
        name: `${label} Claude model`,
      });
      await userEvent.click(picker);
      expect(
        await screen.findByRole("option", { name: "Claude Live" }),
      ).toBeVisible();
      expect(screen.queryByRole("option", { name: /Balanced/ })).toBeNull();
      await userEvent.keyboard("{Escape}");
      expect(picker).toHaveFocus();
    }
  });

  it("surfaces a shell-plugin failure when opening the Ollama site", async () => {
    mockLoad(makeSettings());
    openUrl.mockRejectedValueOnce(new Error("no browser"));
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );

    const user = userEvent.setup();
    await user.click(
      within(
        await screen.findByRole("navigation", { name: "Settings categories" }),
      ).getByRole("button", { name: "Models" }),
    );
    // The setup steps are in view, not behind an info button.
    expect(screen.getByText("ollama pull")).toBeVisible();
    await user.click(await screen.findByRole("link", { name: "Ollama" }));

    expect(
      await screen.findByText("Couldn’t open ollama.com. no browser"),
    ).toBeVisible();
  });

  it("does not discover a partial credential before debounced autosave", async () => {
    let claudeRequests = 0;
    invoke.mockImplementation((cmd: string, args?: { provider?: string }) => {
      if (cmd === "list_engines") return Promise.resolve([]);
      if (cmd === "get_settings") {
        return Promise.resolve({ settings: makeSettings(), warnings: [] });
      }
      if (cmd === "get_model_catalog") {
        if (args?.provider === "claude") {
          claudeRequests += 1;
          return Promise.resolve(catalog("claude", "cli", "saved-account"));
        }
        return Promise.resolve(
          catalog(args?.provider ?? "local", "cli", "current"),
        );
      }
      return Promise.resolve();
    });
    const user = userEvent.setup();
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );

    await waitFor(() => expect(claudeRequests).toBe(1));
    invoke.mockClear();

    await user.click(
      within(
        screen.getByRole("navigation", { name: "Settings categories" }),
      ).getByRole("button", { name: "Models" }),
    );
    await user.type(screen.getByLabelText("Local API key"), "s");
    expect(
      invoke.mock.calls.some(([command]) => command === "save_settings"),
    ).toBe(false);
    expect(
      invoke.mock.calls.filter(
        ([command, args]) =>
          command === "get_model_catalog" &&
          (args as { provider?: string } | undefined)?.provider === "claude",
      ),
    ).toHaveLength(0);
  });

  it("refreshes a cloud catalog after an API mode and credential change is saved", async () => {
    const apiSettings = {
      anthropic_api_key: "sk-complete-key",
      claude_access_mode: "api",
    };
    const credentialRefresh = expect.objectContaining({
      provider: "claude",
      refresh: true,
      settings: expect.objectContaining(apiSettings),
    });
    let finishSaving = () => {};
    const saving = new Promise<void>((resolve) => {
      finishSaving = resolve;
    });
    invoke.mockImplementation(
      (
        cmd: string,
        args?: {
          provider?: string;
          refresh?: boolean;
          settings?: Settings;
        },
      ) => {
        if (cmd === "list_engines") return Promise.resolve([]);
        if (cmd === "get_settings") {
          return Promise.resolve({ settings: makeSettings(), warnings: [] });
        }
        if (cmd === "get_model_catalog") {
          if (args?.provider === "claude") {
            const api = args.settings?.claude_access_mode === "api";
            return Promise.resolve(
              catalog(
                "claude",
                api ? "api" : "cli",
                api ? "new-account" : "saved-account",
              ),
            );
          }
          return Promise.resolve(
            catalog(args?.provider ?? "local", "cli", "current"),
          );
        }
        if (
          cmd === "save_settings" &&
          args?.settings?.anthropic_api_key === apiSettings.anthropic_api_key
        ) {
          return saving;
        }
        return Promise.resolve();
      },
    );
    const user = userEvent.setup();
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );

    await user.click(
      within(
        await screen.findByRole("navigation", { name: "Settings categories" }),
      ).getByRole("button", { name: "Models" }),
    );
    await chooseOption(
      user,
      screen.getByLabelText("Anthropic connection"),
      /^Direct API · API key/,
    );
    await user.type(screen.getByLabelText("Claude API key"), "sk-complete-key");
    await user.click(
      screen.getByRole("button", { name: "Save Claude API key" }),
    );
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("save_settings", {
        settings: expect.objectContaining(apiSettings),
      }),
    );
    expect(invoke).not.toHaveBeenCalledWith(
      "get_model_catalog",
      credentialRefresh,
    );
    finishSaving();
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith(
        "get_model_catalog",
        credentialRefresh,
      ),
    );
  });
});
