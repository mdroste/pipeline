import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import SettingsPageComponent from "./SettingsPage";
import type { ComponentProps } from "react";
// Existing Review behavior tests enter Reviews explicitly after the navigation redesign.
const SettingsPage = (props: ComponentProps<typeof SettingsPageComponent>) => (
  <SettingsPageComponent initialSection="workflow" {...props} />
);
import { makeSettings, paddleEngine } from "../test/settingsFixtures";
import { chooseOption, selectValue } from "../test/selectHelpers";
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

describe("SettingsPage workflow", () => {
  beforeEach(() => {
    localStorage.clear();
    invoke.mockReset();
    confirmDialog.mockReset();
    openUrl.mockReset();
    openUrl.mockResolvedValue(undefined);
  });

  it("saves a dedicated Merge provider default", async () => {
    const user = userEvent.setup();
    mockLoad(makeSettings());
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );

    await screen.findByRole("heading", { name: "Review models" });
    await user.click(screen.getAllByText("Combining reviewer findings")[0]);
    const mergeProviders = screen.getByRole("group", {
      name: "Combining reviewer findings providers",
    });
    await user.click(
      within(mergeProviders).getByRole("button", { name: "ChatGPT" }),
    );

    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("save_settings", {
        settings: {
          default_merge_agent: "codex",
          default_merge_model_overrides: {},
          default_merge_effort_overrides: {},
        },
      }),
    );
  });

  it("lets a stage go back to following the default", async () => {
    const user = userEvent.setup();
    const settings = {
      ...makeSettings(),
      default_sequential_agent: "codex",
      default_sequential_model_overrides: {
        "codex:cli": { mode: "pinned" as const, model: "sol" },
      },
    };
    mockLoad(settings);
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );

    await screen.findByRole("heading", { name: "Review models" });
    await user.click(screen.getAllByText("Follow-up steps")[0]);
    await user.click(
      within(
        screen.getByRole("group", { name: "Follow-up steps providers" }),
      ).getByRole("button", { name: "Default review model" }),
    );

    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("save_settings", {
        settings: {
          default_sequential_agent: "",
          default_sequential_model_overrides: {},
          default_sequential_effort_overrides: {},
        },
      }),
    );
  });

  it("offers a connected provider as the usage-limit backup", async () => {
    const user = userEvent.setup();
    mockLoad({ ...makeSettings(), openai_api_key: "", google_api_key: "key" });
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
        dependencies={{
          ready: true,
          deps: [
            {
              name: "ChatGPT (reviews)",
              found: true,
              version: "",
              path: "",
              required: false,
              hint: "",
              authenticated: false,
            },
          ],
        }}
      />,
    );

    await user.click(
      await screen.findByRole("switch", {
        name: "Continue after an account usage limit",
      }),
    );
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith(
        "save_settings",
        expect.objectContaining({
          settings: expect.objectContaining({
            usage_limit_fallback_agent: "antigravity",
          }),
        }),
      ),
    );
  });

  it("prefers a backup that can take over Claude subscription calls", async () => {
    const user = userEvent.setup();
    mockLoad({ ...makeSettings(), google_api_key: "key" });
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
        dependencies={{
          ready: true,
          deps: [
            {
              name: "ChatGPT (reviews)",
              found: true,
              version: "",
              path: "",
              required: false,
              hint: "",
              authenticated: true,
            },
          ],
        }}
      />,
    );

    await user.click(
      await screen.findByRole("switch", {
        name: "Continue after an account usage limit",
      }),
    );
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith(
        "save_settings",
        expect.objectContaining({
          settings: expect.objectContaining({
            usage_limit_fallback_agent: "codex",
          }),
        }),
      ),
    );
    expect(
      screen.queryByText(
        /Claude subscription calls use only another subscription as a backup/,
      ),
    ).not.toBeInTheDocument();
  });

  it("says when Claude subscription calls can’t use the backup", async () => {
    mockLoad({
      ...makeSettings(),
      google_api_key: "key",
      usage_limit_fallback_agent: "antigravity",
    });
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );
    expect(
      await screen.findByText(
        /Claude subscription calls use only another subscription as a backup/,
      ),
    ).toBeVisible();
  });

  it("explains that a backup needs a second connected provider", async () => {
    mockLoad(makeSettings());
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
        dependencies={{
          ready: true,
          deps: [
            {
              name: "ChatGPT (reviews)",
              found: true,
              version: "",
              path: "",
              required: false,
              hint: "",
              authenticated: false,
            },
            {
              name: "Local LLM server",
              found: false,
              version: "",
              path: "",
              required: false,
              hint: "",
            },
          ],
        }}
      />,
    );
    expect(
      await screen.findByRole("switch", {
        name: "Continue after an account usage limit",
      }),
    ).toBeDisabled();
    expect(
      screen.getByText(/Connect a second provider to use a backup/),
    ).toBeVisible();
  });

  it("keeps execution controls in Reviews and saves a two-hour step limit", async () => {
    const user = userEvent.setup();
    mockLoad(makeSettings());
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );

    await screen.findByLabelText("Model calls at once");

    const maxConcurrentAgents = screen.getByLabelText("Model calls at once");
    expect(maxConcurrentAgents).toHaveValue("8");
    expect(maxConcurrentAgents).toHaveAttribute("max", "8");
    const timeLimit = screen.getByRole("combobox", { name: "Step time limit" });
    expect(selectValue(timeLimit)).toBe("2700");
    expect(timeLimit).toHaveTextContent("45 minutes · Default");
    await chooseOption(user, timeLimit, "120 minutes");
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("save_settings", {
        settings: { step_timeout_secs: 7200 },
      }),
    );
    expect(screen.getByLabelText("Step retries")).toHaveValue("1");

    await user.click(screen.getByRole("button", { name: "PDF reading" }));
    const pdfTimeLimit = screen.getByRole("combobox", {
      name: "PDF extraction time limit",
    });
    expect(selectValue(pdfTimeLimit)).toBe("2700");
    expect(pdfTimeLimit).toHaveTextContent("45 minutes · Default");
    await chooseOption(user, pdfTimeLimit, "60 minutes");
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("save_settings", {
        settings: {
          pdf_extraction_timeout_secs: 3600,
        },
      }),
    );
  });

  it("offers only the Full Parser as a local PDF extractor", async () => {
    mockLoad(makeSettings(), [], [paddleEngine()]);
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );
    await userEvent.click(
      await screen.findByRole("button", { name: "PDF reading" }),
    );
    expect(
      screen.getByRole("radio", {
        name: /^Full Parser, Best quality/,
      }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("radio", { name: /PaddleOCR-VL.*Q8/ }),
    ).not.toBeInTheDocument();
    const engineHeading = screen.getByRole("heading", {
      name: "Full Parser",
    });
    expect(engineHeading).toBeVisible();
    expect(screen.getByText("Not installed")).toBeVisible();
    expect(screen.queryByText("Speed and memory")).not.toBeVisible();
    expect(screen.queryByText("Document structure")).not.toBeVisible();
    expect(
      screen.queryByRole("combobox", { name: "Concurrent pages" }),
    ).not.toBeVisible();
    expect(
      screen.queryByRole("switch", {
        name: "Layout detection and reading order",
      }),
    ).not.toBeVisible();
  });

  it("ranks the ways to read a PDF from best to basic quality", async () => {
    mockLoad(makeSettings(), [], [paddleEngine()]);
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );
    await userEvent.click(
      await screen.findByRole("button", { name: "PDF reading" }),
    );

    const paddle = screen.getByRole("radio", {
      name: /^Full Parser, Best quality/,
    });
    const llm = screen.getByRole("radio", { name: /^Your model\b/ });
    const pdftotext = screen.getByRole("radio", { name: /^Text layer\b/ });

    expect(screen.getByText("Best quality")).toBeVisible();
    expect(screen.getByText("High quality")).toBeVisible();
    expect(screen.getByText("Basic quality")).toBeVisible();
    expect(screen.getByText(/Uses model calls/)).toBeVisible();
    expect(
      paddle.compareDocumentPosition(llm) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    expect(
      llm.compareDocumentPosition(pdftotext) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
  });

  it("reveals Full Parser tuning when the parser is installed", async () => {
    mockLoad(makeSettings(), [], [paddleEngine({ installed: true })]);
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );
    await userEvent.click(
      await screen.findByRole("button", { name: "PDF reading" }),
    );
    expect(await screen.findByText("Document structure")).not.toBeVisible();
    await userEvent.click(await screen.findByText("Full Parser tuning"));

    const engineHeading = screen.getByRole("heading", {
      name: "Full Parser",
    });
    const recognitionSettings = await screen.findByText("Speed and memory");
    expect(
      engineHeading.compareDocumentPosition(recognitionSettings) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    expect(screen.getByText("Document structure")).toBeVisible();
  });

  it("shows the automatic default using an installed Full Parser", async () => {
    const user = userEvent.setup();
    mockLoad(
      { ...makeSettings(), pdf_extractor: "auto" },
      [],
      [paddleEngine({ installed: true })],
    );
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );
    await user.click(
      await screen.findByRole("button", { name: "PDF reading" }),
    );

    expect(screen.getByRole("radio", { name: /^Automatic/ })).toBeChecked();
    expect(
      await screen.findByText(/Uses the Full Parser if it’s installed/),
    ).toBeVisible();

    await user.click(screen.getByRole("radio", { name: /^Your model/ }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("save_settings", {
        settings: { pdf_extractor: "llm" },
      }),
    );
  });

  it("shows and saves Full Parser performance controls", async () => {
    const user = userEvent.setup();
    mockLoad(makeSettings(), [], [paddleEngine({ installed: true })]);
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );
    await user.click(
      await screen.findByRole("button", { name: "PDF reading" }),
    );
    await userEvent.click(await screen.findByText("Full Parser tuning"));
    await user.click(
      screen.getByRole("radio", {
        name: /^Full Parser, Best quality/,
      }),
    );

    const choose = (name: string, label: string) =>
      chooseOption(user, screen.getByRole("combobox", { name }), label);
    await choose("Concurrent pages", "2 pages (faster)");
    await choose("Image batch size", "2,048 tokens (faster)");
    await choose("Flash Attention", "On");
    await choose("Maximum page output", "8,192 tokens (very dense pages)");
    await choose("Page retries", "2 retries");

    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("save_settings", {
        settings: {
          pdf_extractor: "paddleocr-vl-full",
          paddle_page_concurrency: 2,
          paddle_mtmd_batch_tokens: 2048,
          paddle_flash_attention: "on",
          paddle_max_output_tokens: 8192,
          paddle_page_retries: 2,
        },
      }),
    );
  });

  it("shows and saves full-parser structure controls", async () => {
    const user = userEvent.setup();
    mockLoad(makeSettings(), [], [paddleEngine({ installed: true })]);
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );
    await user.click(
      await screen.findByRole("button", { name: "PDF reading" }),
    );
    await userEvent.click(await screen.findByText("Full Parser tuning"));
    await user.click(
      screen.getByRole("radio", {
        name: /^Full Parser, Best quality/,
      }),
    );
    const layoutThreshold = screen.getByRole("combobox", {
      name: "Layout confidence threshold",
    });
    expect(layoutThreshold).toHaveTextContent("0.30 · Default");
    await chooseOption(user, layoutThreshold, "0.70 (fewest regions)");
    await chooseOption(
      user,
      screen.getByRole("combobox", { name: "Overlapping layout boxes" }),
      "Keep both",
    );
    await user.click(
      screen.getByRole("switch", { name: "Merge tables across pages" }),
    );
    await user.click(
      screen.getByRole("switch", { name: "Keep equation numbers" }),
    );

    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("save_settings", {
        settings: {
          pdf_extractor: "paddleocr-vl-full",
          paddle_full_layout_threshold: 0.7,
          paddle_full_layout_threshold_version: 1,
          paddle_full_layout_merge_bboxes_mode: "union",
          paddle_full_merge_tables: false,
          paddle_full_show_formula_numbers: false,
        },
      }),
    );
  });

  it("keeps the previous-report comparison off by default and persists opt-in", async () => {
    const user = userEvent.setup();
    mockLoad(makeSettings());
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );

    await user.click(await screen.findByRole("button", { name: "Reviews" }));
    const reconciliation = screen.getByRole("switch", {
      name: /compare with the previous report/i,
    });
    expect(reconciliation).toHaveAttribute("aria-checked", "false");

    await user.click(reconciliation);
    expect(reconciliation).toHaveAttribute("aria-checked", "true");

    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("save_settings", {
        settings: {
          auto_revision_reconciliation: true,
        },
      }),
    );
  });
});
