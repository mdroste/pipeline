import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  GET_STARTED_KEY,
  openGetStarted,
  readGetStarted,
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
    "Detection looked only in standard install folders, your PATH and this project's folder.",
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
          label: "PaddleOCR-VL 1.6 Full Parser",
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

const sheet = () =>
  screen.findByRole("dialog", { name: "Get started with Pipeline" });

beforeEach(() => {
  localStorage.clear();
  invoke.mockReset().mockImplementation(respond);
});

const step = (name: string) =>
  within(screen.getByRole("dialog")).getByRole("heading", { name });

describe("Get started sheet", () => {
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
      await within(dialog).findByText("Connection check failed"),
    ).toBeVisible();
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
      await within(dialog).findByText("Verified: Anthropic"),
    ).toBeVisible();
    expect(within(dialog).getByText(/A model is connected/)).toBeVisible();
    await user.click(
      within(dialog).getByRole("button", { name: "4. Try it out" }),
    );
    expect(
      within(dialog).getByRole("list", { name: "Setup summary" }),
    ).toHaveTextContent("Models · API keys");
  });

  it("opens once on a first launch and stays closed after it is dismissed", async () => {
    const user = userEvent.setup();
    const { unmount } = renderHost();
    const dialog = await sheet();
    expect(
      within(dialog).getByRole("heading", { name: "Models" }),
    ).toBeVisible();
    expect(
      within(dialog)
        .getAllByRole("button")
        .filter((button) => /^\d\. /.test(button.textContent ?? ""))
        .map((button) => button.textContent),
    ).toEqual([
      "1. Models",
      "2. Reading PDFs",
      "3. Project tools",
      "4. Try it out",
    ]);
    await waitFor(() =>
      expect(
        within(dialog).getByRole("button", { name: "Next: Reading PDFs" }),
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
    localStorage.setItem("pipeline.ui.route", "#/home");
    renderHost();
    await act(async () => {});
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(localStorage.getItem(GET_STARTED_KEY)).toBeNull();
  });

  it("shows connection states and links to Settings without changing settings", async () => {
    const user = userEvent.setup();
    const navigate = vi.spyOn(router, "navigate").mockResolvedValue(true);
    renderHost();
    const dialog = await sheet();
    const list = within(dialog).getByRole("list", {
      name: "Model connections",
    });
    await waitFor(() =>
      expect(within(list).getByText("Not signed in")).toBeVisible(),
    );
    expect(within(list).getByText("Installed and signed in")).toBeVisible();
    expect(within(list).getByText("Saved: Anthropic")).toBeVisible();
    expect(within(list).getByText("Not running")).toBeVisible();
    expect(within(dialog).getByRole("status")).toHaveTextContent(
      /A model is connected/,
    );

    await user.click(
      within(dialog).getByRole("button", {
        name: /(?:Connect|Manage) ChatGPT in Settings/,
      }),
    );
    expect(navigate).toHaveBeenCalledWith({
      page: "settings",
      section: "providers",
      targetId: "workspace-provider",
    });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(invoke).not.toHaveBeenCalledWith("save_settings", expect.anything());
    navigate.mockRestore();
  });

  it("explains how reviews read PDFs and installs the Full Parser in place", async () => {
    const user = userEvent.setup();
    renderHost();
    const dialog = await sheet();
    await user.click(
      within(dialog).getByRole("button", { name: "Next: Reading PDFs" }),
    );
    expect(step("Reading PDFs")).toHaveFocus();
    // The fixture settings chose the selected model in Settings.
    await waitFor(() =>
      expect(within(dialog).getByRole("status")).toHaveTextContent(
        "Reviews read PDFs with your selected model.",
      ),
    );
    const methods = within(dialog).getByRole("list", {
      name: "Ways to read a PDF",
    });
    expect(within(methods).getByText("Full Parser")).toBeVisible();
    expect(within(methods).getByText("pdftotext")).toBeVisible();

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

  it("looks for project tools when the step opens and explains each one", async () => {
    const user = userEvent.setup();
    renderHost();
    const dialog = await sheet();
    expect(invoke).not.toHaveBeenCalledWith(
      "workbench_detect_toolchains",
      expect.anything(),
    );
    await user.click(
      within(dialog).getByRole("button", { name: "3. Project tools" }),
    );
    expect(step("Tools for your projects")).toHaveFocus();
    expect(invoke).toHaveBeenCalledWith("workbench_detect_toolchains", {
      workspaceId: null,
    });
    const tools = await within(dialog).findByRole("list", {
      name: "Research tools",
    });
    expect(within(tools).getByText("Python 3.12")).toBeVisible();
    expect(within(tools).getByText("/usr/bin/python3")).toBeVisible();
    expect(
      within(tools).getByText(
        /Run Python scripts in your project’s environment/,
      ),
    ).toBeVisible();
    // Tools that weren't found are named once, together.
    expect(
      within(dialog).getByText(
        /Not found: TeX, Stata, R, Jupyter, Julia, Quarto, Typst, MATLAB\./,
      ),
    ).toBeVisible();
    expect(within(dialog).getByText(/Detection looked only/)).toBeVisible();

    // Moving between steps doesn't look again.
    await user.click(within(dialog).getByRole("button", { name: "Back" }));
    await user.click(
      within(dialog).getByRole("button", { name: "Next: Project tools" }),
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
      within(dialog).getByRole("button", { name: "3. Project tools" }),
    );
    await within(dialog).findByRole("list", { name: "Research tools" });
    await user.click(
      within(dialog).getByRole("button", { name: "Next: Try it out" }),
    );
    expect(step("Try it out")).toHaveFocus();
    const summary = within(dialog).getByRole("list", { name: "Setup summary" });
    await waitFor(() =>
      expect(summary).toHaveTextContent("Models · Claude Code"),
    );
    expect(summary).toHaveTextContent(
      "Reading PDFs · With your selected model",
    );
    expect(summary).toHaveTextContent("Project tools · Found Python");

    await user.click(
      within(summary).getByRole("button", { name: "Change Reading PDFs" }),
    );
    expect(step("Reading PDFs")).toBeVisible();
    await user.click(
      within(dialog).getByRole("button", { name: "4. Try it out" }),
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

  it("finishes with Done and starts the researcher's own work from the end", async () => {
    const user = userEvent.setup();
    const { props } = renderHost();
    const dialog = await sheet();
    await user.click(
      within(dialog).getByRole("button", { name: "4. Try it out" }),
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
      within(dialog).getByRole("button", { name: "Next: Reading PDFs" }),
    );
    await user.click(
      within(dialog).getByRole("button", { name: "PDF settings" }),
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
      within(await sheet()).getByRole("heading", { name: "Reading PDFs" }),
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
      within(dialog).getByRole("button", { name: "4. Try it out" }),
    );
    await user.click(
      within(dialog).getByRole("button", { name: /^See an example review/ }),
    );
    const example = await screen.findByRole("dialog", {
      name: "Example review",
    });
    expect(
      screen.queryByRole("dialog", { name: "Get started with Pipeline" }),
    ).toBeNull();
    await user.click(
      within(example).getByRole("button", { name: "Back to setup" }),
    );
    expect(
      within(await sheet()).getByRole("heading", { name: "Try it out" }),
    ).toBeVisible();
    // Visiting the example is not a dismissal.
    expect(readGetStarted()?.dismissedAt ?? null).toBeNull();
  });

  it("keeps the tool check across a visit to the example review", async () => {
    const user = userEvent.setup();
    renderHost();
    const dialog = await sheet();
    await user.click(
      within(dialog).getByRole("button", { name: "3. Project tools" }),
    );
    await within(dialog).findByRole("list", { name: "Research tools" });
    await user.click(
      within(dialog).getByRole("button", { name: "Next: Try it out" }),
    );
    await user.click(
      within(dialog).getByRole("button", { name: /^See an example review/ }),
    );
    await user.click(
      within(
        await screen.findByRole("dialog", { name: "Example review" }),
      ).getByRole("button", { name: "Back to setup" }),
    );
    const summary = within(await sheet()).getByRole("list", {
      name: "Setup summary",
    });
    expect(summary).toHaveTextContent("Project tools · Found Python");
    expect(
      invoke.mock.calls.filter(
        ([name]) => name === "workbench_detect_toolchains",
      ),
    ).toHaveLength(1);
  });
});
