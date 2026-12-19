import { describe, it, expect, vi } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import DepsCheck from "./DepsCheck";
import type { DepStatus, DepsReport } from "../lib/settingsTypes";

const openUrl = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/plugin-shell", () => ({ open: openUrl }));

function dep(overrides: Partial<DepStatus>): DepStatus {
  return {
    name: "Claude CLI",
    found: true,
    version: "1.0.0",
    path: "/usr/local/bin/claude",
    required: true,
    hint: "install it",
    ...overrides,
  };
}

describe("DepsCheck", () => {
  it("treats a signed-out provider as optional in the system check", () => {
    render(
      <DepsCheck
        scope="system"
        report={{
          ready: false,
          deps: [
            dep({
              authenticated: false,
              cli_auth_status: "signed_out",
              hint: "Sign in to Claude.",
            }),
            dep({ name: "ChatGPT (reviews)", authenticated: true }),
          ],
        }}
        onDismiss={() => {}}
      />,
    );
    const models = screen.getByRole("region", { name: "Model access" });
    expect(within(models).getByText("Ready")).toBeVisible();
    expect(within(models).getByText("Sign-in needed")).toBeVisible();
    expect(within(models).getByText("Connected")).toBeVisible();
    expect(screen.queryByText("Sign in to Claude.")).not.toBeInTheDocument();
    expect(screen.queryByText("Needs attention")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Close" })).toBeVisible();
  });

  it("asks for one connection when no provider is signed in", () => {
    render(
      <DepsCheck
        scope="system"
        report={{
          ready: false,
          deps: [
            dep({ authenticated: false }),
            dep({ name: "ChatGPT (reviews)", authenticated: false }),
          ],
        }}
        onDismiss={() => {}}
      />,
    );
    expect(
      screen.getByText("Connect at least one provider in Settings → Models."),
    ).toBeVisible();
    expect(screen.getByRole("button", { name: "Close" })).toBeVisible();
  });

  it("keeps success color on the status dot, off the text and row", () => {
    render(
      <DepsCheck
        report={{
          ready: true,
          deps: [dep({ cli_auth_status: "signed_in" })],
        }}
        onDismiss={() => {}}
      />,
    );
    const row = screen.getByText("Claude").closest("li")!;
    expect(row.className).not.toMatch(/success/);
    const pill = within(row).getByText("Connected");
    expect(pill).toHaveClass("status-pill", "ui-status--ok");
    expect(pill.className).not.toMatch(/text-success/);
    expect(pill.querySelector(".ui-status-dot")).not.toBeNull();
  });

  it("opens with a progress message before the first result arrives", () => {
    render(<DepsCheck report={null} checking onDismiss={() => {}} />);
    expect(screen.getByRole("dialog")).toHaveAccessibleDescription(
      "Checking setup…",
    );
    for (const name of ["Model access", "PDF parsing"]) {
      const section = screen.getByRole("region", { name });
      expect(section).toHaveAttribute("aria-busy", "true");
      expect(within(section).getByText("Checking")).toBeVisible();
    }
    expect(screen.queryByText("Needs attention")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Close" })).toBeVisible();
  });

  it("keeps the last result on screen while a newer check runs", () => {
    render(
      <DepsCheck
        report={{
          ready: false,
          deps: [dep({ authenticated: false })],
        }}
        checking
        onDismiss={() => {}}
      />,
    );
    const models = screen.getByRole("region", { name: "Model access" });
    expect(within(models).getByText("Claude")).toBeVisible();
    expect(within(models).getByText("Checking")).toBeVisible();
    expect(within(models).queryByText("Needs attention")).toBeNull();
    expect(
      screen.queryByText(/Check the required model connections/),
    ).not.toBeInTheDocument();
  });

  it("explains a failed check and offers another attempt", async () => {
    const onRetry = vi.fn();
    const user = userEvent.setup();
    render(
      <DepsCheck
        report={null}
        error="The workflow could not be read."
        onRetry={onRetry}
        onDismiss={() => {}}
      />,
    );
    expect(screen.getByRole("alert")).toHaveTextContent(
      "The workflow could not be read.",
    );
    expect(screen.getByRole("dialog")).toHaveAccessibleDescription(
      "Couldn’t finish checking setup.",
    );
    await user.click(screen.getByRole("button", { name: "Retry" }));
    expect(onRetry).toHaveBeenCalledOnce();
  });

  it("shows the managed Workflow sign-in as ready without CLI authentication", () => {
    render(
      <DepsCheck
        report={{
          ready: true,
          deps: [
            dep({
              name: "ChatGPT (reviews)",
              authenticated: true,
              cli_auth_status: undefined,
            }),
          ],
        }}
        onDismiss={() => {}}
      />,
    );
    const models = screen.getByRole("region", { name: "Model access" });
    expect(within(models).getByText("ChatGPT")).toBeVisible();
    expect(within(models).getByText("Connected")).toBeVisible();
    expect(within(models).getByText("Ready")).toBeVisible();
  });

  it("highlights a required connection failure even when another provider is ready", () => {
    const hint =
      "The ChatGPT connection for reviews is in use by another Pipeline process";
    render(
      <DepsCheck
        report={{
          ready: false,
          deps: [
            dep({ authenticated: true, required: false }),
            dep({ name: "ChatGPT (reviews)", authenticated: false, hint }),
            dep({ name: "Google API", found: false, required: false }),
          ],
        }}
        onDismiss={() => {}}
      />,
    );
    const models = screen.getByRole("region", { name: "Model access" });
    expect(within(models).getByText("Needs attention")).toBeVisible();
    expect(
      within(within(models).getByText("ChatGPT").closest("li")!).getByText(
        "Sign-in needed",
      ),
    ).toHaveClass("ui-status--attention");
    expect(
      within(within(models).getByText("Gemini").closest("li")!).getByText(
        "API key needed",
      ),
    ).toBeVisible();
    expect(within(models).getByText(hint)).toBeVisible();
    // An unused provider that is not set up needs no remedy.
    expect(within(models).queryByText(/install it/)).not.toBeInTheDocument();
  });

  it("includes hidden required blockers in their section and shows their remedy", () => {
    render(
      <DepsCheck
        report={{
          ready: false,
          deps: [
            dep({
              name: "Local LLM server",
              found: false,
              hint: "Start the local server.",
            }),
            dep({
              name: "PDF extractor configuration",
              found: false,
              hint: "Choose a supported extractor.",
            }),
          ],
        }}
        onDismiss={() => {}}
      />,
    );
    const models = screen.getByRole("region", { name: "Model access" });
    const pdf = screen.getByRole("region", { name: "PDF parsing" });
    expect(within(models).getByText("Needs attention")).toBeVisible();
    expect(
      within(models).getByText("Local model:").parentElement,
    ).toHaveTextContent("Local model: Start the local server.");
    expect(within(pdf).getByText("Needs attention")).toBeVisible();
    expect(
      within(pdf).getByText("Choose a supported extractor."),
    ).toBeVisible();
  });

  it("opens an official platform installation guide in the system browser", async () => {
    openUrl.mockResolvedValueOnce(undefined);
    const report: DepsReport = {
      ready: false,
      deps: [
        dep({
          found: false,
          version: "",
          path: "",
          hint: "Install Claude Code using the official Windows instructions.",
          help_url: "https://code.claude.com/docs/en/installation",
        }),
      ],
    };
    render(<DepsCheck report={report} onDismiss={() => {}} />);
    const link = screen.getByRole("link", {
      name: "Official installation guide",
    });
    expect(link).toHaveAttribute(
      "href",
      "https://code.claude.com/docs/en/installation",
    );
    await userEvent.setup().click(link);
    expect(openUrl).toHaveBeenCalledWith(
      "https://code.claude.com/docs/en/installation",
    );
  });

  it("shows separate ready sections when model access and PDF parsing are available", () => {
    const report: DepsReport = {
      ready: true,
      deps: [
        dep({
          name: "Claude CLI",
          authenticated: true,
          cli_auth_status: "signed_in",
        }),
      ],
    };
    render(<DepsCheck report={report} onDismiss={() => {}} />);
    expect(
      screen.getByRole("region", { name: "Model access" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("region", { name: "PDF parsing" }),
    ).toBeInTheDocument();
    expect(
      screen.getByText(/needs a subscription or API\s+key/),
    ).toBeInTheDocument();
    expect(screen.getByText("Connected")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Close" })).toBeInTheDocument();
  });

  it("shows a model-access blocker when no provider is usable", () => {
    const report: DepsReport = {
      ready: false,
      deps: [
        dep({
          name: "Claude CLI",
          found: false,
          required: true,
          version: "",
          path: "",
        }),
      ],
    };
    render(<DepsCheck report={report} onDismiss={() => {}} />);
    expect(screen.getByText("Sign-in needed")).toBeInTheDocument();
    expect(
      screen.getByText(/Check the required model connections/),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Close" })).toBeInTheDocument();
  });

  it("keeps unused model providers optional when the required provider is ready", () => {
    const report: DepsReport = {
      ready: true,
      deps: [
        dep({
          name: "Claude CLI",
          found: false,
          required: false,
          version: "",
          path: "",
        }),
        dep({ name: "Codex CLI", authenticated: true, required: true }),
        dep({
          name: "Google API",
          found: false,
          required: false,
          version: "",
          path: "",
        }),
      ],
    };
    render(<DepsCheck report={report} onDismiss={() => {}} />);
    const models = screen.getByRole("region", { name: "Model access" });
    expect(within(models).getByText("Ready")).toBeInTheDocument();
    expect(within(models).getByText("Sign-in needed")).toBeInTheDocument();
    expect(within(models).getByText("API key needed")).toBeInTheDocument();
    expect(
      screen.queryByText(/Check the required model connections/),
    ).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Close" })).toBeInTheDocument();
  });

  it("links a missing required PaddleOCR-VL extractor to PDF extraction settings", async () => {
    const onOpenPdfSettings = vi.fn();
    const report: DepsReport = {
      ready: false,
      deps: [
        dep({
          name: "PaddleOCR-VL Full Parser",
          found: false,
          required: true,
          version: "",
          path: "",
          hint: "Recommended for PDFs: Install from Settings → PDF Extraction.",
        }),
      ],
    };
    render(
      <DepsCheck
        report={report}
        onDismiss={() => {}}
        onOpenPdfSettings={onOpenPdfSettings}
      />,
    );
    // A review set to use the Full Parser can't run without it.
    expect(screen.getByText("Full Parser")).toBeInTheDocument();
    expect(screen.getByText("Required")).toHaveClass("ui-status--error");
    expect(screen.queryByText(/PaddleOCR/)).not.toBeInTheDocument();
    expect(
      screen.getByText(/Required PDF parsing tools are missing\./),
    ).toBeInTheDocument();
    const settingsLink = screen.getByRole("link", {
      name: "Settings → Reviews → PDF extraction",
    });
    expect(settingsLink).toHaveAttribute("href", "#paddleocr-local-engine");
    await userEvent.setup().click(settingsLink);
    expect(onOpenPdfSettings).toHaveBeenCalledOnce();
    expect(screen.getByRole("button", { name: "Not now" })).toBeInTheDocument();
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Install Full Parser" }));
    expect(onOpenPdfSettings).toHaveBeenCalledTimes(2);
  });

  it("shows 'not signed in' for a required dep that is present but unauthenticated", () => {
    const report: DepsReport = {
      ready: false,
      deps: [
        dep({
          name: "Claude CLI",
          authenticated: false,
          cli_auth_status: "signed_out",
        }),
      ],
    };
    render(<DepsCheck report={report} onDismiss={() => {}} />);
    expect(screen.getByText("Sign-in needed")).toBeInTheDocument();
    expect(
      screen.getByText(/Check the required model connections/),
    ).toBeInTheDocument();
  });

  it("distinguishes an unverified sign-in from a signed-out account", () => {
    const hint =
      "Claude CLI sign-in could not be verified. Run `claude auth login`, then refresh this check.";
    const report: DepsReport = {
      ready: false,
      deps: [
        dep({
          name: "Claude CLI",
          authenticated: undefined,
          cli_auth_status: "unknown",
          hint,
        }),
      ],
    };
    render(<DepsCheck report={report} onDismiss={() => {}} />);
    expect(screen.getByText("Not checked")).toBeInTheDocument();
    expect(screen.queryByText("Sign-in needed")).not.toBeInTheDocument();
    expect(screen.getByText(hint)).toBeInTheDocument();
    expect(
      screen.getByText(/Check the required model connections/),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Close" })).toBeInTheDocument();
  });

  it("shows Google API readiness without a CLI sign-in state", () => {
    const report: DepsReport = {
      ready: true,
      deps: [
        dep({
          name: "Google API",
          found: true,
          required: true,
          authenticated: true,
          cli_auth_status: undefined,
          path: "",
          version: "direct API",
          hint: "API key configured.",
        }),
      ],
    };
    render(<DepsCheck report={report} onDismiss={() => {}} />);
    const models = screen.getByRole("region", { name: "Model access" });
    expect(within(models).getByText("Gemini")).toBeInTheDocument();
    expect(within(models).getByText("Connected")).toBeInTheDocument();
    expect(within(models).getByText("Ready")).toBeInTheDocument();
    expect(
      screen.queryByText(/sign-in needed|not checked/i),
    ).not.toBeInTheDocument();
  });

  it("hides internal and bundled dependency cards", () => {
    const report: DepsReport = {
      ready: true,
      deps: [
        dep({ name: "Claude CLI", authenticated: true }),
        dep({ name: "Local LLM server", required: false }),
        dep({ name: "PDF extractor configuration", required: false }),
        dep({ name: "pdftoppm", required: false }),
        dep({ name: "pdftotext", required: false }),
      ],
    };
    render(<DepsCheck report={report} onDismiss={() => {}} />);
    expect(screen.getByText("Claude")).toBeInTheDocument();
    expect(screen.queryByText("Local model")).not.toBeInTheDocument();
    expect(
      screen.queryByText("PDF extractor configuration"),
    ).not.toBeInTheDocument();
    expect(screen.queryByText("pdftoppm")).not.toBeInTheDocument();
    expect(screen.queryByText("pdftotext")).not.toBeInTheDocument();
  });

  it("reports a missing required bundled PDF tool without exposing its executable", () => {
    const report: DepsReport = {
      ready: false,
      deps: [
        dep({ name: "Claude CLI", authenticated: true }),
        dep({
          name: "pdftotext",
          found: false,
          required: true,
          version: "",
          path: "",
        }),
      ],
    };
    render(<DepsCheck report={report} onDismiss={() => {}} />);
    expect(screen.queryByText("pdftotext")).not.toBeInTheDocument();
    expect(
      screen.getByText(
        "Bundled PDF tools are unavailable. Reinstall Pipeline.",
      ),
    ).toBeInTheDocument();
    const pdfSection = screen.getByRole("region", { name: "PDF parsing" });
    expect(within(pdfSection).getByText("Needs attention")).toBeInTheDocument();
  });

  it("shows a configured API key as ready even when the CLI is signed out", () => {
    const report: DepsReport = {
      ready: true,
      deps: [
        dep({
          authenticated: true,
          cli_auth_status: "signed_out",
          version: "direct API",
          hint: "API key configured — CLI not required.",
        }),
      ],
    };
    render(<DepsCheck report={report} onDismiss={() => {}} />);
    expect(screen.getByText("Connected")).toBeInTheDocument();
    expect(screen.queryByText("Sign-in needed")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Close" })).toBeInTheDocument();
  });

  it("treats missing optional PDF tools as non-blocking", () => {
    const report: DepsReport = {
      ready: true,
      deps: [
        dep({
          name: "PaddleOCR-VL Full Parser",
          found: false,
          required: false,
          version: "",
          path: "",
        }),
      ],
    };
    render(<DepsCheck report={report} onDismiss={() => {}} />);
    expect(screen.getByText("Recommended")).toBeInTheDocument();
    expect(
      screen.queryByText(/Required PDF parsing tools are missing/),
    ).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Close" })).toBeInTheDocument();
  });

  it("invokes onDismiss when the action button is clicked", async () => {
    const onDismiss = vi.fn();
    const report: DepsReport = {
      ready: true,
      deps: [dep({ authenticated: true })],
    };
    render(<DepsCheck report={report} onDismiss={onDismiss} />);
    await userEvent.setup().click(screen.getByRole("button"));
    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  it("is a labeled modal with Escape and managed initial focus", async () => {
    const onDismiss = vi.fn();
    const report: DepsReport = {
      ready: true,
      deps: [dep({ authenticated: true })],
    };
    const user = userEvent.setup();
    render(<DepsCheck report={report} onDismiss={onDismiss} />);
    expect(
      screen.getByRole("dialog", { name: "Ready to review?" }),
    ).toHaveAttribute("aria-modal", "true");
    const close = screen.getByRole("button", { name: "Close" });
    await waitFor(() => expect(close).toHaveFocus());
    expect(
      screen.queryByRole("button", { name: "Refresh" }),
    ).not.toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(onDismiss).toHaveBeenCalledOnce();
  });

  it("speaks of reviews in general when opened with no review in sight", () => {
    render(
      <DepsCheck
        report={{
          ready: false,
          deps: [dep({ name: "ChatGPT (reviews)", found: false })],
        }}
        onDismiss={() => {}}
      />,
    );
    expect(
      screen.getByText(
        "Complete the highlighted setup before running this review.",
      ),
    ).toBeVisible();
    expect(
      screen.getByText(
        "Each provider this review uses needs a subscription or API key.",
      ),
    ).toBeVisible();
    expect(screen.queryByText(/workflow/i)).not.toBeInTheDocument();
  });
});
it("targets the provider that blocks the review even without a hint", async () => {
  const onOpenModels = vi.fn();
  render(
    <DepsCheck
      scope="review"
      report={{
        ready: false,
        deps: [dep({}), dep({ name: "Google API", found: false, hint: "" })],
      }}
      onOpenModels={onOpenModels}
      onDismiss={vi.fn()}
    />,
  );
  await userEvent
    .setup()
    .click(screen.getByRole("button", { name: "Open model settings" }));
  expect(onOpenModels).toHaveBeenCalledWith("google-provider");
});

it("makes the fix the main button and walking away the quiet one", async () => {
  const onOpenModels = vi.fn();
  const onDismiss = vi.fn();
  render(
    <DepsCheck
      scope="system"
      report={{ ready: false, deps: [dep({ authenticated: false })] }}
      onOpenModels={onOpenModels}
      onDismiss={onDismiss}
    />,
  );
  expect(screen.getByRole("dialog", { name: "Setup check" })).toBeVisible();
  const open = screen.getByRole("button", { name: "Open model settings" });
  expect(open).toHaveClass("ui-button--primary");
  const notNow = screen.getByRole("button", { name: "Not now" });
  expect(notNow).not.toHaveClass("ui-button--primary");
  await userEvent.setup().click(notNow);
  expect(onDismiss).toHaveBeenCalledOnce();
});
