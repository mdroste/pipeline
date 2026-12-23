import { useState } from "react";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { makeSettings } from "../../test/settingsFixtures";
import type { DepsReport, Settings } from "../../lib/settingsTypes";
import type { ModelCatalog } from "../../lib/reviewModelTypes";
import { DEFAULT_PREFERENCES } from "../../lib/appPreferences";
import { withAccessMode, defaultModelSummary } from "../../lib/providers";
import DefaultModelSettings from "./DefaultModelSettings";
import { settingsSearchEntries } from "./search";
import {
  chooseOption,
  selectOptionLabels,
  selectValue,
} from "../../test/selectHelpers";

const model = (id: string, supported_efforts: string[]) => ({
  id,
  display_name: id.toUpperCase(),
  description: "",
  is_default: false,
  supported_efforts,
  capabilities: [],
  deprecated: false,
});

const catalogs = {
  claude: {
    models: [model("opus", ["low", "high", "max"]), model("haiku", ["low"])],
    roles: [],
  },
  local: { models: [model("llama", [])], roles: [] },
} as unknown as Record<string, ModelCatalog>;

let latest: Settings;
function Harness({
  initial,
  dependencies,
}: {
  initial: Partial<Settings>;
  dependencies?: DepsReport | null;
}) {
  const [settings, setSettings] = useState<Settings>({
    ...makeSettings(),
    ...initial,
  });
  latest = settings;
  return (
    <DefaultModelSettings
      settings={settings}
      setSettings={setSettings}
      catalogs={catalogs}
      catalogBlocked={{}}
      dependencies={dependencies}
    />
  );
}

describe("DefaultModelSettings", () => {
  it("keeps live defaults compact and separate from saved explicit choices", async () => {
    const user = userEvent.setup();
    const settings = {
      ...makeSettings(),
      preferred_provider: "codex",
      default_model_chosen: true,
      default_model: "model-b",
      default_effort: "high",
    };
    const live = {
      ...catalogs.claude,
      provider: "codex",
      transport: "cli",
      default_model: "model-a",
      models: [
        {
          ...model("model-a", ["low", "medium", "high"]),
          default_effort: "medium",
        },
        {
          ...model("model-b", ["low", "medium", "high"]),
          default_effort: "low",
        },
      ],
    } as ModelCatalog;
    const setSettings = vi.fn();
    const { rerender } = render(
      <DefaultModelSettings
        settings={settings}
        setSettings={setSettings}
        catalogs={{ codex: live }}
        catalogBlocked={{}}
      />,
    );
    const modelSelect = screen.getByLabelText("Default model");
    await user.click(modelSelect);
    expect(
      screen.getByRole("option", { name: "MODEL-A (auto)" }),
    ).toBeVisible();
    await user.keyboard("{Escape}");
    expect(modelSelect).toHaveFocus();
    const thinking = screen.getByLabelText("Default thinking");
    expect(selectValue(thinking)).toBe("high");
    await user.click(thinking);
    expect(
      within(screen.getByRole("listbox")).getAllByRole("option")[0],
    ).toHaveTextContent("Low (default)ChatGPT default thinking: Low");
    await user.keyboard("{Escape}");
    await chooseOption(user, thinking, "Low (default)");
    expect(setSettings).toHaveBeenLastCalledWith(
      expect.objectContaining({ default_effort: "" }),
    );
    rerender(
      <DefaultModelSettings
        settings={{ ...settings, default_model: "", default_effort: "" }}
        setSettings={setSettings}
        catalogs={{ codex: live }}
        catalogBlocked={{}}
      />,
    );
    expect(selectValue(thinking)).toBe("");
    expect(thinking).toHaveTextContent("Medium (default)");
    rerender(
      <DefaultModelSettings
        settings={{ ...settings, default_model: "", default_effort: "" }}
        setSettings={setSettings}
        catalogs={{ codex: live }}
        catalogBlocked={{ codex: true }}
      />,
    );
    expect(thinking).toHaveTextContent("Provider default");
  });

  it("waits for a choice and says what happens until then", async () => {
    const user = userEvent.setup();
    render(<Harness initial={{}} />);

    expect(selectValue(screen.getByLabelText("Default provider"))).toBe("");
    expect(screen.getByLabelText("Default provider")).toHaveTextContent(
      "Choose a provider",
    );
    expect(screen.getByLabelText("Default model")).toBeDisabled();
    expect(
      screen.getByText(/reviews use Claude and new conversations start on/),
    ).toBeVisible();

    await chooseOption(
      user,
      screen.getByLabelText("Default provider"),
      "OpenAI",
    );
    expect(latest).toMatchObject({
      preferred_provider: "codex",
      codex_access_mode: "subscription",
      default_model_chosen: true,
    });
    expect(screen.queryByText(/until you choose/i)).not.toBeInTheDocument();
  });

  it("says reviews use ChatGPT once a plan is connected", () => {
    render(<Harness initial={{ preferred_provider: "codex" }} />);
    // Still nobody's choice: the pickers wait for one.
    expect(selectValue(screen.getByLabelText("Default provider"))).toBe("");
    expect(
      screen.getByText(
        "Until you choose, reviews and new conversations use ChatGPT.",
      ),
    ).toBeVisible();
  });

  it("lists each provider once and offers Claude connections separately", async () => {
    const user = userEvent.setup();
    render(
      <Harness
        initial={{
          default_model_chosen: true,
          default_model: "opus",
          default_effort: "high",
        }}
      />,
    );

    const provider = screen.getByLabelText("Default provider");
    expect(await selectOptionLabels(user, provider)).toEqual([
      "Anthropic",
      "OpenAI",
      "Google",
      "Local / custom",
    ]);
    expect(selectValue(provider)).toBe("claude");
    const connection = screen.getByLabelText("Default connection");
    expect(await selectOptionLabels(user, connection)).toHaveLength(3);
    await chooseOption(user, connection, "Claude Code · Console billing");
    expect(latest).toMatchObject({
      preferred_provider: "claude",
      claude_access_mode: "code_api",
      default_model: "",
      default_effort: "",
    });
    expect(connection).toHaveAccessibleDescription(
      /Uses your Console sign-in in Claude Code/,
    );
    await user.click(screen.getByLabelText("Default model"));
    await user.click(screen.getByRole("option", { name: "OPUS" }));
    await chooseOption(user, screen.getByLabelText("Default thinking"), "High");
    await chooseOption(user, connection, "Direct API · API key");
    expect(latest).toMatchObject({
      preferred_provider: "claude",
      claude_access_mode: "api",
      default_model: "",
      default_effort: "",
    });
    expect(connection).toHaveAccessibleDescription(
      /Uses the Anthropic API key saved in Pipeline/,
    );
    await chooseOption(user, connection, "Claude Code · Subscription");
    expect(latest.claude_access_mode).toBe("subscription");
    expect(connection).toHaveAccessibleDescription(
      /Uses your Claude Code subscription sign-in/,
    );
  });

  it.each([
    ["subscription", "claude"],
    ["code_api", "claude-code-api"],
    ["api", "anthropic-api"],
  ] as const)(
    "loads the saved %s connection without changing its defaults",
    (mode, id) => {
      const settings = {
        ...makeSettings(),
        default_model_chosen: true,
        claude_access_mode: mode,
        anthropic_api_key: "saved-key",
        default_model: "opus",
        default_effort: "high",
      };
      const setSettings = vi.fn();
      render(
        <DefaultModelSettings
          settings={settings}
          setSettings={setSettings}
          catalogs={catalogs}
          catalogBlocked={{}}
        />,
      );
      expect(selectValue(screen.getByLabelText("Default provider"))).toBe(
        "claude",
      );
      expect(selectValue(screen.getByLabelText("Default connection"))).toBe(id);
      expect(screen.getByLabelText("Default model")).toHaveTextContent("OPUS");
      expect(selectValue(screen.getByLabelText("Default thinking"))).toBe(
        "high",
      );
      expect(setSettings).not.toHaveBeenCalled();
    },
  );

  it("retains each provider's connection when switching providers", async () => {
    const user = userEvent.setup();
    render(
      <Harness
        initial={{
          default_model_chosen: true,
          claude_access_mode: "code_api",
          codex_access_mode: "api",
          openai_api_key: "saved-openai",
          anthropic_api_key: "saved-anthropic",
        }}
      />,
    );
    const provider = screen.getByLabelText("Default provider");
    await chooseOption(user, provider, "OpenAI");
    expect(selectValue(screen.getByLabelText("Default connection"))).toBe(
      "openai-api",
    );
    await chooseOption(user, provider, "Anthropic");
    expect(selectValue(screen.getByLabelText("Default connection"))).toBe(
      "claude-code-api",
    );
    expect(latest).toMatchObject({
      codex_access_mode: "api",
      claude_access_mode: "code_api",
      openai_api_key: "saved-openai",
      anthropic_api_key: "saved-anthropic",
    });
    await chooseOption(
      user,
      screen.getByLabelText("Default connection"),
      "Claude Code · Subscription",
    );
    await chooseOption(user, provider, "OpenAI");
    await chooseOption(user, provider, "Anthropic");
    expect(selectValue(screen.getByLabelText("Default connection"))).toBe(
      "claude",
    );
  });

  it("sets thinking only for a model that offers it", async () => {
    const user = userEvent.setup();
    render(<Harness initial={{ default_model_chosen: true }} />);

    expect(screen.getByLabelText("Default thinking")).toBeDisabled();
    await user.click(screen.getByLabelText("Default model"));
    await user.click(screen.getByRole("option", { name: "OPUS" }));
    await chooseOption(user, screen.getByLabelText("Default thinking"), "High");
    expect(latest).toMatchObject({
      default_model: "opus",
      default_effort: "high",
    });

    // Haiku has no High, so the level clears rather than silently failing.
    await user.click(screen.getByLabelText("Default model"));
    await user.click(screen.getByRole("option", { name: "HAIKU" }));
    expect(latest).toMatchObject({
      default_model: "haiku",
      default_effort: "",
    });
  });

  it("labels connections that aren't ready but still lets you pick them", async () => {
    const user = userEvent.setup();
    render(
      <Harness
        initial={{ default_model_chosen: true }}
        dependencies={
          {
            ready: false,
            deps: [
              {
                name: "Claude CLI",
                found: true,
                cli_auth_status: "signed_in",
              },
            ],
          } as DepsReport
        }
      />,
    );

    const connection = screen.getByLabelText("Default connection");
    expect(await selectOptionLabels(user, connection)).toEqual([
      "Claude Code · Subscription",
      "Claude Code · Console billing",
      "Direct API · API key (not connected)",
    ]);
    await chooseOption(
      user,
      connection,
      "Direct API · API key (not connected)",
    );
    expect(latest.claude_access_mode).toBe("api");

    await chooseOption(
      user,
      screen.getByLabelText("Default provider"),
      "Google",
    );
    expect(latest.preferred_provider).toBe("antigravity");
    expect(screen.getByText("Not connected.")).toBeVisible();
    expect(
      screen.queryByLabelText("Default connection"),
    ).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Set up connection" }),
    ).toBeVisible();
  });

  it("keeps a saved model visible when it is no longer offered", async () => {
    const user = userEvent.setup();
    render(
      <Harness
        initial={{ default_model_chosen: true, default_model: "retired" }}
      />,
    );
    expect(screen.getByLabelText("Default model")).toHaveTextContent(
      "retired · Unavailable",
    );
    await user.click(screen.getByLabelText("Default model"));
    expect(
      screen.getByRole("option", { name: "retired · Unavailable" }),
    ).toHaveAttribute("aria-disabled", "true");
  });

  it("uses the local server's own model setting", async () => {
    const user = userEvent.setup();
    render(
      <Harness
        initial={{ default_model_chosen: true, preferred_provider: "local" }}
      />,
    );

    await user.click(screen.getByLabelText("Default model"));
    await user.click(screen.getByRole("option", { name: "LLAMA" }));
    expect(latest.local_model).toBe("llama");
    expect(latest.default_model).toBeFalsy();
  });
});

describe("the shared default", () => {
  it("clears its model when its connection's access mode changes", () => {
    const settings = {
      ...makeSettings(),
      default_model: "opus",
      default_effort: "high",
    };
    expect(withAccessMode(settings, "claude", "api")).toMatchObject({
      claude_access_mode: "api",
      default_model: "",
      default_effort: "",
    });
    expect(withAccessMode(settings, "codex", "api")).toMatchObject({
      codex_access_mode: "api",
      default_model: "opus",
    });
  });

  it("summarizes the connection, model, and thinking level", () => {
    expect(
      defaultModelSummary(
        { ...makeSettings(), default_model: "opus", default_effort: "high" },
        catalogs,
      ),
    ).toBe("Claude Code · OPUS · High");
    // An unset default names who picks the model rather than "Automatic".
    expect(defaultModelSummary(makeSettings(), catalogs)).toBe(
      "Claude Code · Claude Code's choice",
    );
  });

  it("is still found by its old name in Settings search", () => {
    const entry = settingsSearchEntries(
      makeSettings(),
      DEFAULT_PREFERENCES,
      "light",
    ).find(({ keywords }) => keywords?.includes("Preferred provider"));
    expect(entry).toMatchObject({
      section: "providers",
      target: "default-model",
      label: "Default model",
    });
  });
});
