import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import {
  GET_STARTED_KEY,
  openGetStarted,
  readGetStarted,
  saveGetStarted,
} from "../../lib/getStarted";
import { router } from "../../lib/router";
import type { DepStatus, DepsReport } from "../../lib/settingsTypes";
import { makeSettings } from "../../test/settingsFixtures";
import GetStartedHost from "./GetStartedHost";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: () => Promise.resolve(() => {}),
}));

const dep = (overrides: Partial<DepStatus>): DepStatus => ({
  name: "Claude CLI",
  found: true,
  version: "1.0.0",
  path: "/usr/local/bin/claude",
  required: false,
  hint: "",
  ...overrides,
});

const dependencies: DepsReport = {
  ready: true,
  deps: [
    dep({ cli_auth_status: "signed_in" }),
    dep({ name: "Local LLM server", found: false }),
    dep({ name: "pdftoppm" }),
    dep({ name: "pdftotext" }),
    dep({ name: "PaddleOCR-VL Full Parser", found: false }),
  ],
};

const toolchains = {
  platform: "macos",
  tools: [
    {
      kind: "python",
      adapter: "python",
      label: "Python 3.12",
      path: "/usr/bin/python3",
      source: "path",
      version: "3.12.4",
      versionText: "Python 3.12.4",
      versionSource: "probe",
      sha256: null,
      sizeBytes: null,
      note: null,
    },
  ],
  project: null,
  boundary:
    "Detection looked only in standard install folders, your PATH and this project’s folder.",
};

function respond(command: string) {
  switch (command) {
    case "chatgpt_account_status":
      return Promise.resolve({
        account: {
          status: "none",
          email: null,
          planType: null,
          unsupportedAccountType: null,
          requiresOpenaiAuth: true,
        },
        epoch: 1,
        version: "0.165.0",
        loginInProgress: false,
      });
    case "get_settings":
      return Promise.resolve({
        settings: { ...makeSettings(), anthropic_api_key: "sk-ant-test" },
        warnings: [],
      });
    case "workbench_detect_toolchains":
      return Promise.resolve(toolchains);
    case "list_engines":
      return Promise.resolve([
        {
          id: "paddleocr-vl-parser",
          label: "Full Parser",
          description: "Reads PDFs on this computer.",
          installed: false,
          version: "",
          entry_path: "",
          system_path: "",
          est_download_mb: 2900,
          est_disk_mb: 3800,
          managed_stack_mb: 0,
          installing: false,
          install_progress: null,
        },
      ]);
    case "install_engine":
      return Promise.resolve();
    default:
      return Promise.reject(new Error(`unexpected ${command}`));
  }
}

function renderHost(
  overrides: Partial<Parameters<typeof GetStartedHost>[0]> = {},
) {
  const props = {
    dependencies,
    dependenciesLoading: false,
    onCheckDependencies: vi.fn(),
    onNewReview: vi.fn(),
    onNewProject: vi.fn(),
    ...overrides,
  };
  const view = render(<GetStartedHost {...props} />);
  return { props, ...view };
}

// The sheet and the example Review are lazy chunks. Their first transform can
// take longer than a findBy wait when the machine is busy, so load them once
// before the tests; each test still waits for the dialog to render.
beforeAll(async () => {
  await Promise.all([import("./GetStartedSheet"), import("./ExampleReview")]);
}, 30_000);

const sheet = () =>
  screen.findByRole("dialog", { name: "Get started with Pipeline" });

// Rendering the sample report is the heaviest step in this file.
const exampleReview = () =>
  screen.findByRole("dialog", { name: "Example review" }, { timeout: 5_000 });

// These tests begin after the Welcome card, which a first launch shows before
// the guide; Welcome.test.tsx covers the card.
beforeEach(() => {
  localStorage.clear();
  saveGetStarted({ welcomed: true });
  invoke.mockReset().mockImplementation(respond);
});

const step = (name: string) =>
  within(screen.getByRole("dialog")).getByRole("heading", { name });

describe("Get started sheet", () => {
  it("keeps examples available when PDF tools work but no model is connected", async () => {
    const user = userEvent.setup();
    invoke.mockImplementation((command: string) =>
      command === "get_settings"
        ? Promise.resolve({
            settings: { ...makeSettings(), pdf_extractor: "pdftotext" },
          })
        : respond(command),
    );
    renderHost({
      dependencies: {
        ...dependencies,
        deps: dependencies.deps.filter((tool) => tool.name !== "Claude CLI"),
      },
    });
    const dialog = await sheet();
    await user.click(
      within(dialog).getByRole("button", { name: "Next: Setup summary" }),
    );
    const summary = within(dialog).getByRole("list", { name: "Setup summary" });
    await waitFor(() =>
      expect(summary).toHaveTextContent("Model access · None connected yet"),
    );
    expect(summary).toHaveTextContent(
      "PDF reading · With the PDF’s text layer",
    );
    expect(
      within(dialog).getByRole("button", {
        name: "2. Setup summary, needs setup",
      }),
    ).toBeVisible();
    expect(
      within(summary).getByRole("button", { name: "Connect a model" }),
    ).toBeVisible();
    expect(
      within(dialog).getByRole("button", { name: /^See an example review/ }),
    ).toBeEnabled();
    expect(
      within(dialog).getByRole("button", {
        name: /^Explore an example project/,
      }),
    ).toBeEnabled();
  });

  it("flags missing PDF tools separately from working and unverified connections", async () => {
    const user = userEvent.setup();
    renderHost({
      dependencies: {
        ...dependencies,
        deps: dependencies.deps.filter((tool) => tool.name !== "pdftoppm"),
      },
    });
    const dialog = await sheet();
    await user.click(
      within(dialog).getByRole("button", { name: "Next: Setup summary" }),
    );
    const summary = within(dialog).getByRole("list", { name: "Setup summary" });
    await waitFor(() =>
      expect(summary).toHaveTextContent("Model access · Claude"),
    );
    expect(summary).toHaveTextContent("Saved: Anthropic. Verify the key");
    expect(summary).toHaveTextContent("PDF reading · Unavailable");
    expect(within(summary).getByRole("alert")).toHaveTextContent(
      "no method can read PDFs",
    );
    expect(
      within(dialog).getByRole("button", {
        name: "2. Setup summary, has a problem",
      }),
    ).toBeVisible();
  });

  it("only marks a saved API key ready after a successful live credential check", async () => {
    const user = userEvent.setup();
    let resolveCatalog: ((catalog: unknown) => void) | undefined;
    invoke.mockImplementation((command: string) =>
      command === "get_model_catalog"
        ? new Promise((resolve) => {
            resolveCatalog = resolve;
          })
        : respond(command),
    );
    renderHost({ dependencies: { deps: [], ready: false } });
    const dialog = await sheet();
    const verify = await within(dialog).findByRole("button", {
      name: "Verify API keys",
    });
    await user.click(verify);
    expect(
      within(dialog).getByRole("button", { name: "Checking API keys…" }),
    ).toBeDisabled();
    await act(async () =>
      resolveCatalog?.({
        source: "provider_api",
        transport: "api",
        stale: true,
        models: [{}],
      }),
    );
    expect(
      await within(dialog).findByText(/^Couldn’t verify Anthropic\./),
    ).toBeVisible();
    expect(within(dialog).getByText("Problem")).toBeVisible();
    await user.click(verify);
    await act(async () =>
      resolveCatalog?.({
        source: "provider_api",
        transport: "api",
        stale: false,
        models: [{}],
      }),
    );
    expect(
      await within(dialog).findByText("Verified: Anthropic."),
    ).toBeVisible();
    expect(within(dialog).getByText(/A model is connected/)).toBeVisible();
    await user.click(
      within(dialog).getByRole("button", { name: /^2\. Setup summary/ }),
    );
    expect(
      within(dialog).getByRole("list", { name: "Setup summary" }),
    ).toHaveTextContent("Model access · Anthropic API");
  });

  it("opens once on a first launch and stays closed after it is dismissed", async () => {
    const user = userEvent.setup();
    const { unmount } = renderHost();
    const dialog = await sheet();
    expect(
      within(dialog).getByRole("heading", { name: "Connect a model" }),
    ).toBeVisible();
    const steps = within(
      within(dialog).getByRole("list", { name: "Setup steps" }),
    ).getAllByRole("button");
    expect(steps.map((button) => button.textContent)).toEqual([
      expect.stringMatching(/^1\. Connect a model/),
      expect.stringMatching(/^2\. Setup summary/),
    ]);
    // Each step says whether it is done: Claude is signed in here.
    await waitFor(() =>
      expect(steps[0]).toHaveAccessibleName("1. Connect a model, done"),
    );
    await waitFor(() =>
      expect(
        within(dialog).getByRole("button", { name: "Next: Setup summary" }),
      ).toHaveFocus(),
    );
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(readGetStarted()?.dismissedAt).toEqual(expect.any(String));
    unmount();

    renderHost();
    await act(async () => {});
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    // Home and Settings reopen it on request.
    act(() => openGetStarted());
    expect(await sheet()).toBeVisible();
  });

  it("does not open by itself over an existing installation", async () => {
    localStorage.clear();
    localStorage.setItem("pipeline.ui.route", "#/home");
    renderHost();
    await act(async () => {});
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(localStorage.getItem(GET_STARTED_KEY)).toBeNull();
  });

  it("shows connection states and signs in to ChatGPT in place", async () => {
    const user = userEvent.setup();
    const navigate = vi.spyOn(router, "navigate").mockResolvedValue(true);
    invoke.mockImplementation((command: string) =>
      command === "chatgpt_login_start"
        ? Promise.resolve({ loginId: "login-1", epoch: 1 })
        : respond(command),
    );
    renderHost();
    const dialog = await sheet();
    const list = within(dialog).getByRole("list", {
      name: "Model connections",
    });
    const row = (name: string) =>
      within(list).getByText(name, { selector: "p" }).closest("li")!;
    await waitFor(() =>
      expect(
        within(row("ChatGPT")).getByRole("button", {
          name: "Continue with ChatGPT",
        }),
      ).toBeEnabled(),
    );
    expect(within(row("Claude")).getByText("Connected")).toBeVisible();
    expect(within(row("API key")).getByText("Not checked")).toBeVisible();
    expect(
      within(row("API key")).getByText(/^Saved: Anthropic\./),
    ).toBeVisible();
    expect(within(row("Local models")).queryByRole("status")).toBeNull();
    expect(within(dialog).getByRole("status")).toHaveTextContent(
      /A model is connected/,
    );

    await user.click(
      within(row("ChatGPT")).getByRole("button", {
        name: "Continue with ChatGPT",
      }),
    );
    expect(invoke).toHaveBeenCalledWith("chatgpt_login_start", {
      another: false,
    });
    // The guide stays open while the browser sign-in runs.
    expect(screen.getByRole("dialog")).toBeVisible();

    await user.click(
      within(dialog).getByRole("button", {
        name: "More options in Settings → Models",
      }),
    );
    expect(navigate).toHaveBeenCalledWith({
      page: "settings",
      section: "providers",
      targetId: undefined,
    });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(invoke).not.toHaveBeenCalledWith("save_settings", expect.anything());
    navigate.mockRestore();
  });

  it("saves an API key in place and verifies it before calling it connected", async () => {
    const user = userEvent.setup();
    let stored = { ...makeSettings() };
    invoke.mockImplementation((command: string) => {
      if (command === "get_settings")
        return Promise.resolve({ settings: stored, warnings: [] });
      if (command === "save_settings") {
        stored = { ...stored, openai_api_key: "__saved__" };
        return Promise.resolve();
      }
      if (command === "get_model_catalog")
        return Promise.resolve({
          source: "provider_api",
          transport: "api",
          stale: false,
          models: [{}],
        });
      return respond(command);
    });
    renderHost();
    const dialog = await sheet();
    await user.click(
      await within(dialog).findByRole("button", { name: "Add a key" }),
    );
    await user.click(within(dialog).getByRole("radio", { name: "OpenAI" }));
    await user.type(
      within(dialog).getByLabelText("OpenAI API key"),
      " sk-test ",
    );
    await user.click(
      within(dialog).getByRole("button", { name: "Save OpenAI API key" }),
    );
    expect(invoke).toHaveBeenCalledWith("save_settings", {
      settings: { openai_api_key: "sk-test" },
    });
    expect(await within(dialog).findByText("Verified: OpenAI.")).toBeVisible();
    expect(invoke).toHaveBeenCalledWith(
      "get_model_catalog",
      expect.objectContaining({ provider: "codex", refresh: true }),
    );
    // Reviews keep the ChatGPT sign-in until the researcher switches.
    expect(
      within(dialog).getByText(/Reviews keep your ChatGPT sign-in/),
    ).toBeVisible();
  });

  it("offers an example before any model is connected", async () => {
    const user = userEvent.setup();
    renderHost();
    const dialog = await sheet();
    await user.click(
      within(dialog).getByRole("button", { name: "Try an example first" }),
    );
    const example = await exampleReview();
    await user.click(
      within(example).getByRole("button", { name: "Back to setup" }),
    );
    expect(
      within(await sheet()).getByRole("heading", { name: "Connect a model" }),
    ).toBeVisible();
  });

  it("shows how reviews read PDFs and installs the Full Parser in place", async () => {
    const user = userEvent.setup();
    renderHost();
    const dialog = await sheet();
    await user.click(
      within(dialog).getByRole("button", { name: "Next: Setup summary" }),
    );
    expect(step("Setup summary")).toHaveFocus();
    const summary = within(dialog).getByRole("list", { name: "Setup summary" });
    // The fixture settings chose the selected model in Settings.
    await waitFor(() =>
      expect(summary).toHaveTextContent("PDF reading · With your model"),
    );
    await user.click(
      await within(dialog).findByRole("button", {
        name: /Install \(~2\.9 GB\)/,
      }),
    );
    expect(invoke).toHaveBeenCalledWith("install_engine", {
      engineId: "paddleocr-vl-parser",
    });
    expect(invoke).not.toHaveBeenCalledWith("save_settings", expect.anything());
  });

  it("looks for research tools when the last step opens and lists what it found", async () => {
    const user = userEvent.setup();
    renderHost();
    const dialog = await sheet();
    expect(invoke).not.toHaveBeenCalledWith(
      "workbench_detect_toolchains",
      expect.anything(),
    );
    await user.click(
      within(dialog).getByRole("button", { name: /^2\. Setup summary/ }),
    );
    expect(invoke).toHaveBeenCalledWith("workbench_detect_toolchains", {
      workspaceId: null,
    });
    const summary = within(dialog).getByRole("list", { name: "Setup summary" });
    await waitFor(() =>
      expect(summary).toHaveTextContent("Optional tools · Installed: Python"),
    );
    await user.click(
      within(dialog).getByRole("button", { name: "Optional tools details" }),
    );
    const tools = within(dialog).getByRole("list", { name: "Research tools" });
    expect(within(tools).getByText("Python 3.12")).toBeVisible();
    expect(within(tools).getByText("/usr/bin/python3")).toBeVisible();
    // Tools that weren't found are named once, together.
    expect(
      within(dialog).getByText(
        /Not found: TeX, Stata, R, Jupyter, Julia, Quarto, Typst, MATLAB\./,
      ),
    ).toBeVisible();

    // Moving between steps doesn't look again.
    await user.click(within(dialog).getByRole("button", { name: "Back" }));
    await user.click(
      within(dialog).getByRole("button", { name: "Next: Setup summary" }),
    );
    expect(
      invoke.mock.calls.filter(
        ([name]) => name === "workbench_detect_toolchains",
      ),
    ).toHaveLength(1);
  });

  it("ends with a summary and the example review and project", async () => {
    const user = userEvent.setup();
    const { props } = renderHost();
    const dialog = await sheet();
    await user.click(
      within(dialog).getByRole("button", { name: "Next: Setup summary" }),
    );
    expect(step("Setup summary")).toHaveFocus();
    const summary = within(dialog).getByRole("list", { name: "Setup summary" });
    await waitFor(() =>
      expect(summary).toHaveTextContent("Model access · Claude"),
    );
    expect(summary).toHaveTextContent("PDF reading · With your model");
    await waitFor(() =>
      expect(summary).toHaveTextContent("Optional tools · Installed: Python"),
    );

    await user.click(
      within(summary).getByRole("button", { name: "Change model" }),
    );
    expect(step("Connect a model")).toBeVisible();
    await user.click(
      within(dialog).getByRole("button", { name: /^2\. Setup summary/ }),
    );

    await user.click(
      within(dialog).getByRole("button", {
        name: /^Explore an example project/,
      }),
    );
    expect(
      screen.queryByRole("dialog", { name: "Get started with Pipeline" }),
    ).toBeNull();
    expect(readGetStarted()?.dismissedAt).toEqual(expect.any(String));
    expect(props.onNewProject).not.toHaveBeenCalled();
  });

  it("finishes with Done and starts the researcher’s own work from the end", async () => {
    const user = userEvent.setup();
    const { props } = renderHost();
    const dialog = await sheet();
    await user.click(
      within(dialog).getByRole("button", { name: /^2\. Setup summary/ }),
    );
    await user.click(
      within(dialog).getByRole("button", { name: "New review" }),
    );
    expect(props.onNewReview).toHaveBeenCalledOnce();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(readGetStarted()?.dismissedAt).toEqual(expect.any(String));

    act(() => openGetStarted());
    await user.click(
      within(await sheet()).getByRole("button", { name: "Done" }),
    );
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("preserves the step while visiting Settings", async () => {
    const user = userEvent.setup();
    const navigate = vi.spyOn(router, "navigate").mockResolvedValue(true);
    renderHost();
    const dialog = await sheet();
    await user.click(
      within(dialog).getByRole("button", { name: "Next: Setup summary" }),
    );
    await user.click(
      within(dialog).getByRole("button", { name: "PDF reading settings" }),
    );
    expect(navigate).toHaveBeenCalledWith({
      page: "settings",
      section: "extraction",
      targetId: "workflow-extraction",
    });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(screen.getByText("Continue setting up Pipeline.")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Return to setup" }));
    expect(
      within(await sheet()).getByRole("heading", { name: "Setup summary" }),
    ).toBeVisible();
    expect(readGetStarted()).toMatchObject({
      step: 1,
      pendingSettings: false,
    });
    expect(invoke).not.toHaveBeenCalledWith("save_settings", expect.anything());
    navigate.mockRestore();
  });

  it("opens the example review from the end and returns to the same step", async () => {
    const user = userEvent.setup();
    renderHost();
    const dialog = await sheet();
    await user.click(
      within(dialog).getByRole("button", { name: /^2\. Setup summary/ }),
    );
    await user.click(
      within(dialog).getByRole("button", { name: /^See an example review/ }),
    );
    const example = await exampleReview();
    expect(
      screen.queryByRole("dialog", { name: "Get started with Pipeline" }),
    ).toBeNull();
    await user.click(
      within(example).getByRole("button", { name: "Back to setup" }),
    );
    expect(
      within(await sheet()).getByRole("heading", { name: "Setup summary" }),
    ).toBeVisible();
    // Visiting the example is not a dismissal.
    expect(readGetStarted()?.dismissedAt ?? null).toBeNull();
  });

  it("keeps the tool check across a visit to the example review", async () => {
    const user = userEvent.setup();
    renderHost();
    const dialog = await sheet();
    await user.click(
      within(dialog).getByRole("button", { name: "Next: Setup summary" }),
    );
    const summary = within(dialog).getByRole("list", { name: "Setup summary" });
    await waitFor(() =>
      expect(summary).toHaveTextContent("Optional tools · Installed: Python"),
    );
    await user.click(
      within(dialog).getByRole("button", { name: /^See an example review/ }),
    );
    await user.click(
      within(await exampleReview()).getByRole("button", {
        name: "Back to setup",
      }),
    );
    const reopened = within(await sheet()).getByRole("list", {
      name: "Setup summary",
    });
    expect(reopened).toHaveTextContent("Optional tools · Installed: Python");
    expect(
      invoke.mock.calls.filter(
        ([name]) => name === "workbench_detect_toolchains",
      ),
    ).toHaveLength(1);
  });

  it("reopens an old four-step position at the last step", async () => {
    localStorage.setItem(
      GET_STARTED_KEY,
      JSON.stringify({
        version: 1,
        dismissedAt: null,
        step: 3,
        welcomed: true,
      }),
    );
    renderHost();
    expect(
      within(await sheet()).getByRole("heading", { name: "Setup summary" }),
    ).toBeVisible();
  });
});
