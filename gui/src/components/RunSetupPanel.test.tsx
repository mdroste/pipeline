import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import RunSetupPanel from "./RunSetupPanel";
import type { PrimaryInputSelection } from "../lib/workflowTypes";

vi.mock("./PaperSelector", () => ({
  default: ({ selection }: { selection?: PrimaryInputSelection | null }) => (
    <p>Shown input: {selection?.paths.join(", ") ?? "none"}</p>
  ),
}));
vi.mock("./WorkflowPanel", () => ({ default: () => null }));
vi.mock("./RunPlanPreview", () => ({ default: () => null }));
vi.mock("./ReviewPdfOptions", () => ({ default: () => null }));
vi.mock("./RunModelChoice", () => ({ default: () => null }));

const selection: PrimaryInputSelection = {
  paths: ["/papers/draft.pdf"],
  interpretation: "document",
  selectionKind: "file",
};

function panel(props: Partial<Parameters<typeof RunSetupPanel>[0]> = {}) {
  localStorage.setItem("pipeline.privacyNoticeAcknowledged.v1", "true");
  return (
    <RunSetupPanel
      authorNote=""
      onAuthorNoteChange={vi.fn()}
      configVersion={0}
      configError={null}
      configLoading={false}
      dependenciesError={null}
      inputMode="document"
      inputSelection={selection}
      listenersReady
      localLlmActive={false}
      paperPath="/papers/draft.pdf"
      preparingRun={false}
      parallelOverrides={null}
      selectionKey={0}
      onConfigureWorkflow={vi.fn()}
      onGenerate={vi.fn()}
      onPaperPathChange={vi.fn()}
      onInputSelectionChange={vi.fn()}
      onPrivacyDetails={vi.fn()}
      onParallelOverridesChange={vi.fn()}
      onProfileChange={vi.fn()}
      onRetryConfig={vi.fn()}
      onRetryDependencies={vi.fn()}
      {...props}
    />
  );
}

function renderPanel(props: Partial<Parameters<typeof RunSetupPanel>[0]> = {}) {
  return render(panel(props));
}

describe("RunSetupPanel", () => {
  it("points at the first missing required file and keeps optional files out of the way", () => {
    const inputs = {
      inputSlots: [
        { key: "rubric", label: "Rubric", mode: "document", required: true },
        { key: "context", label: "Background", mode: "folder" },
      ],
      onExtraInput: vi.fn(),
    };
    const { rerender } = renderPanel(inputs);
    expect(screen.getByRole("button", { name: "Preview" })).toBeDisabled();
    screen.getByRole("button", { name: "Choose Rubric to continue." }).click();
    expect(screen.getByRole("textbox", { name: /Rubric/ })).toHaveFocus();
    expect(
      screen.getByText(/Optional files and folders/).closest("details"),
    ).not.toHaveAttribute("open");
    rerender(
      panel({
        ...inputs,
        extraInputs: { rubric: "guide.pdf", context: "examples" },
      }),
    );
    expect(screen.getByRole("button", { name: "Preview" })).toBeEnabled();
    expect(screen.getByRole("textbox", { name: /Background/ })).toHaveValue(
      "examples",
    );
  });
  it("replaces the previous input picker when starting a new review", () => {
    const { rerender } = renderPanel();
    rerender(panel({ selectionKey: 1, inputSelection: null, paperPath: null }));

    expect(screen.queryByText("Shown input: /papers/draft.pdf")).toBeNull();
    expect(screen.getByText("Shown input: none")).toBeVisible();
  });

  it("shows the input the app holds, so a remount does not hide it", () => {
    renderPanel();
    expect(
      screen.getByText("Shown input: /papers/draft.pdf"),
    ).toBeInTheDocument();
  });

  it("reports a refused launch without blocking another attempt", () => {
    renderPanel({
      launchError:
        "The workflow execution plan could not be prepared: code is invalid",
    });
    const alert = screen.getByRole("alert");
    expect(alert).toHaveTextContent("Couldn't prepare the review.");
    expect(alert).toHaveTextContent("code is invalid");
    expect(alert).not.toHaveTextContent("could not be loaded");
    expect(
      screen.queryByRole("button", { name: "Retry review design" }),
    ).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Preview/ })).toBeEnabled();
  });

  it("offers Match my writing only when it applies", async () => {
    const { rerender } = renderPanel();
    expect(
      screen.queryByRole("checkbox", { name: /Match my writing/ }),
    ).toBeNull();
    const onMatchWritingChange = vi.fn();
    rerender(
      panel({
        matchWritingAvailable: true,
        matchWriting: true,
        onMatchWritingChange,
      }),
    );
    const box = screen.getByRole("checkbox", { name: /Match my writing/ });
    expect(box).toBeChecked();
    expect(box).toHaveAccessibleDescription(/writing samples from About you/);
    box.click();
    expect(onMatchWritingChange).toHaveBeenCalledWith(false);
    rerender(
      panel({
        matchWritingAvailable: true,
        matchWriting: true,
        onMatchWritingChange,
        preparingRun: true,
      }),
    );
    expect(
      screen.getByRole("checkbox", { name: /Match my writing/ }),
    ).toBeDisabled();
  });

  it("still blocks Preview when the workflow setup failed to load", () => {
    renderPanel({ configError: "profile unreadable" });
    expect(
      screen.getByText(/Couldn.t load the review design/),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Preview/ })).toBeDisabled();
  });
});

it("prevents launching an over-limit author note without discarding it", () => {
  renderPanel({ authorNote: "x".repeat(4001) });
  expect(screen.getByRole("button", { name: /Preview/ })).toBeDisabled();
  expect(screen.getByRole("textbox")).toHaveValue("x".repeat(4001));
  expect(screen.getByRole("alert")).toHaveTextContent("4,000");
});

it("keeps review updates errors separate from design errors and retains diagnostics", () => {
  renderPanel({
    listenersReady: false,
    configError: {
      message:
        "Could not receive review updates. Reload the window to reconnect.",
      details: "event permission denied",
    },
  });
  expect(screen.getByRole("alert")).toHaveTextContent(
    "Could not receive review updates",
  );
  expect(screen.getByRole("button", { name: /Preview/ })).toBeDisabled();
  expect(
    screen.queryByRole("button", { name: "Retry review design" }),
  ).toBeNull();
  expect(
    screen.getByText("event permission denied").closest("details"),
  ).not.toHaveAttribute("open");
  expect(screen.getByText("Error details")).toBeVisible();
});
