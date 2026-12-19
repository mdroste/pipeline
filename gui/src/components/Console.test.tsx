import { afterEach, beforeEach, describe, it, expect, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import Console from "./Console";
import type {
  LlmRequestDetails,
  LogEntry,
  UsageState,
} from "../lib/reviewRuntimeTypes";

const NO_TOOL_CALLS = {
  text_file: 0,
  image: 0,
  web: 0,
  shell_or_other: 0,
  unknown: 0,
};

const EMPTY_USAGE: UsageState = {
  total: {
    input: 0,
    output: 0,
    cached: 0,
    cacheWrite: 0,
    modelRoundTrips: 0,
    toolCalls: NO_TOOL_CALLS,
  },
  bySession: {},
};

function log(
  line: string,
  level = "info",
  session: number | null = null,
): LogEntry {
  return { line, level, session, label: null, t: 1_700_000_000_000 };
}

const REQUEST: LlmRequestDetails = {
  provider: "claude",
  provider_label: "Anthropic",
  transport: "api",
  model: "claude-sonnet-4-6",
  model_policy: "Balanced",
  effort: "high",
  tools: ["Read"],
  timeout_secs: 600,
  max_output_tokens: 32_000,
  output_format: "text",
  prompt: "Transcribe the attached paper.",
  prompt_chars: 30,
  system_prompt: "Return Markdown.",
  shared_context: null,
  shared_context_chars: 0,
  pdf_attached: true,
  write_enabled: false,
  working_directory: null,
  read_directories: ["/papers"],
  write_directory: null,
  local_endpoint: null,
};

/** Simulate the reader scrolling the log to `top` in a 200px viewport. */
/** Shows one model call's log through the Model call list. */
async function chooseCall(
  user: ReturnType<typeof userEvent.setup>,
  name: string,
) {
  await user.click(screen.getByRole("combobox", { name: "Model call" }));
  await user.click(screen.getByRole("option", { name }));
}

function scrollTo(element: Element, top: number) {
  Object.defineProperty(element, "scrollHeight", {
    configurable: true,
    value: 10_000,
  });
  Object.defineProperty(element, "clientHeight", {
    configurable: true,
    value: 200,
  });
  element.scrollTop = top;
  fireEvent.scroll(element);
}

describe("Console", () => {
  beforeEach(() => {
    localStorage.clear();
    vi.stubGlobal("PointerEvent", MouseEvent);
  });
  afterEach(() => vi.unstubAllGlobals());
  it("keeps output accessible when its active run reaches a terminal state", () => {
    const { rerender } = render(
      <Console logs={[log("done")]} usage={EMPTY_USAGE} active />,
    );
    expect(
      screen.getByRole("separator", { name: "Resize activity log" }),
    ).toBeVisible();
    rerender(
      <Console logs={[log("done")]} usage={EMPTY_USAGE} active={false} />,
    );
    expect(
      screen.queryByRole("separator", { name: "Resize activity log" }),
    ).toBeVisible();
    expect(screen.getByRole("button", { name: /Activity log/ })).toBeVisible();
  });

  it("surfaces clipboard failures instead of reporting a false success", async () => {
    const user = userEvent.setup();
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText: vi.fn().mockRejectedValue(new Error("denied")) },
    });
    Object.defineProperty(document, "execCommand", {
      configurable: true,
      value: vi.fn().mockReturnValue(false),
    });
    render(<Console logs={[log("copy me")]} usage={EMPTY_USAGE} />);
    await user.click(screen.getByRole("button", { name: "Copy" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Clipboard access failed",
    );
    expect(screen.getByRole("button", { name: "Copy" })).toBeVisible();
    Reflect.deleteProperty(navigator, "clipboard");
    Reflect.deleteProperty(document, "execCommand");
  });

  it("renders all lines by default", () => {
    render(
      <Console
        logs={[
          log("hello world"),
          log("WARNING: careful", "warn"),
          log("ERROR: boom", "error"),
        ]}
        usage={EMPTY_USAGE}
      />,
    );
    expect(screen.getByText("hello world")).toBeInTheDocument();
    expect(screen.getByText("WARNING: careful")).toBeInTheDocument();
    expect(screen.getByText("ERROR: boom")).toBeInTheDocument();
    expect(screen.getByText("3 lines")).toBeInTheDocument();
  });

  it("uses theme-aware chrome and readable log colors", () => {
    render(
      <Console
        logs={[
          log("info line"),
          log("WARNING: careful", "warn"),
          log("ERROR: boom", "error"),
          log("[stderr] diagnostic", "stderr"),
        ]}
        usage={EMPTY_USAGE}
      />,
    );

    expect(screen.getByTestId("console-panel")).toHaveClass(
      "console-panel",
      "bg-surface",
      "border-line",
      "text-ink",
    );
    expect(screen.getByText("info line").parentElement).toHaveClass("text-ink");
    expect(screen.getByText("WARNING: careful").parentElement).toHaveClass(
      "text-amber-600",
      "dark:text-yellow-400",
    );
    expect(screen.getByText("ERROR: boom").parentElement).toHaveClass(
      "text-red-600",
      "dark:text-red-400",
    );
    expect(screen.getByText("[stderr] diagnostic").parentElement).toHaveClass(
      "text-orange-600",
      "dark:text-orange-400",
    );
  });

  it("filters by search text", async () => {
    const user = userEvent.setup();
    render(
      <Console
        logs={[log("apple pie"), log("banana split")]}
        usage={EMPTY_USAGE}
      />,
    );
    await user.type(
      screen.getByRole("searchbox", { name: "Search activity" }),
      "banana",
    );
    expect(screen.queryByText("apple pie")).not.toBeInTheDocument();
    expect(screen.getByText("banana split")).toBeInTheDocument();
    expect(screen.getByText("1 lines")).toBeInTheDocument();
  });

  it("filters to errors only via the level chip", async () => {
    const user = userEvent.setup();
    render(
      <Console
        logs={[
          log("info line"),
          log("WARNING: w", "warn"),
          log("ERROR: e", "error"),
        ]}
        usage={EMPTY_USAGE}
      />,
    );
    await user.click(screen.getByRole("radio", { name: "Errors" }));
    expect(screen.queryByText("info line")).not.toBeInTheDocument();
    expect(screen.queryByText("WARNING: w")).not.toBeInTheDocument();
    expect(screen.getByText("ERROR: e")).toBeInTheDocument();
  });

  it("shows an error count that reflects the whole log, not the filter", () => {
    render(
      <Console
        logs={[
          log("ok"),
          log("ERROR: one", "error"),
          log("ERROR: two", "error"),
        ]}
        usage={EMPTY_USAGE}
      />,
    );
    // The jump-to-error control is labelled with the total error count.
    expect(
      screen.getByRole("button", { name: /^\d+ errors?$/ }),
    ).toHaveTextContent("2 errors");
  });

  it("clears a filter that hides every error when asked for the first error", async () => {
    const user = userEvent.setup();
    render(
      <Console
        logs={[log("banana split"), log("ERROR: one", "error")]}
        usage={EMPTY_USAGE}
      />,
    );
    await user.type(
      screen.getByRole("searchbox", { name: "Search activity" }),
      "banana",
    );
    expect(screen.queryByText("ERROR: one")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: /^\d+ errors?$/ }));
    expect(screen.getByText("ERROR: one")).toBeVisible();
    expect(
      screen.getByRole("searchbox", { name: "Search activity" }),
    ).toHaveValue("");
  });

  it("bounds live DOM rows while preserving counts and error navigation", async () => {
    const user = userEvent.setup();
    const logs = [
      log("ERROR: earliest", "error"),
      ...Array.from({ length: 650 }, (_, index) => log(`line ${index}`)),
    ];
    render(<Console logs={logs} usage={EMPTY_USAGE} />);

    expect(screen.getByText("651 lines")).toBeVisible();
    expect(screen.getByText(/Showing 600 of 651 matching lines/)).toBeVisible();
    expect(screen.queryByText("ERROR: earliest")).not.toBeInTheDocument();
    expect(screen.getByText("line 649")).toBeVisible();

    await user.click(screen.getByRole("button", { name: /^\d+ errors?$/ }));
    expect(screen.getByText("ERROR: earliest")).toBeVisible();
    expect(screen.queryByText("line 649")).not.toBeInTheDocument();
  });

  it("keeps the lines being read in place while new lines arrive", () => {
    const logs = [
      log("ERROR: earliest", "error"),
      ...Array.from({ length: 650 }, (_, index) => log(`line ${index}`)),
    ];
    const { rerender } = render(<Console logs={logs} usage={EMPTY_USAGE} />);
    const scroller = screen.getByText("line 649").closest(".overflow-auto")!;
    scrollTo(scroller, 0);
    const reading = screen.getByText("line 100").parentElement;

    const more = [
      ...logs,
      ...Array.from({ length: 5 }, (_, index) => log(`line ${650 + index}`)),
    ];
    rerender(<Console logs={more} usage={EMPTY_USAGE} />);

    // The window no longer slides: the same rows stay, newer lines wait.
    expect(screen.getByText("line 50")).toBeInTheDocument();
    expect(screen.getByText("line 100").parentElement).toBe(reading);
    expect(screen.queryByText("line 654")).not.toBeInTheDocument();
    const follow = screen.getByRole("button", { name: /Jump to newest/ });
    expect(follow).toHaveTextContent("Jump to newest · 5 more lines");

    fireEvent.click(follow);
    expect(screen.getByText("line 654")).toBeInTheDocument();
    expect(screen.queryByText("line 50")).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /Jump to newest/ }),
    ).not.toBeInTheDocument();
  });

  it("scrolls to the first error once per request, not on every new line", () => {
    const scrollIntoView = vi.fn();
    Object.defineProperty(HTMLElement.prototype, "scrollIntoView", {
      configurable: true,
      value: scrollIntoView,
    });
    try {
      const logs = [
        log("ERROR: earliest", "error"),
        ...Array.from({ length: 650 }, (_, index) => log(`line ${index}`)),
      ];
      const { rerender } = render(<Console logs={logs} usage={EMPTY_USAGE} />);
      fireEvent.click(screen.getByRole("button", { name: /^\d+ errors?$/ }));
      expect(scrollIntoView).toHaveBeenCalledTimes(1);
      expect(scrollIntoView.mock.contexts[0]).toHaveTextContent(
        "ERROR: earliest",
      );

      rerender(
        <Console logs={[...logs, log("line 650")]} usage={EMPTY_USAGE} />,
      );
      rerender(
        <Console
          logs={[...logs, log("line 650"), log("line 651")]}
          usage={EMPTY_USAGE}
        />,
      );
      expect(scrollIntoView).toHaveBeenCalledTimes(1);
      expect(screen.getByText("ERROR: earliest")).toBeInTheDocument();

      fireEvent.click(screen.getByRole("button", { name: /^\d+ errors?$/ }));
      expect(scrollIntoView).toHaveBeenCalledTimes(2);
    } finally {
      Reflect.deleteProperty(HTMLElement.prototype, "scrollIntoView");
    }
  });

  it("opens a collapsed console to show the first error", () => {
    const { rerender } = render(
      <Console
        logs={[log("ERROR: boom", "error")]}
        usage={EMPTY_USAGE}
        active
      />,
    );
    rerender(
      <Console
        logs={[log("ERROR: boom", "error")]}
        usage={EMPTY_USAGE}
        active={false}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: /Activity log/ }));
    expect(screen.queryByText("ERROR: boom")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /^\d+ errors?$/ }));
    expect(screen.getByText("ERROR: boom")).toBeVisible();
  });

  it("decomposes logical input into fresh, cache-read, and cache-write tokens", () => {
    render(
      <Console
        logs={[]}
        usage={{
          total: {
            input: 50_000,
            output: 2_000,
            cached: 40_000,
            cacheWrite: 8_000,
            modelRoundTrips: 0,
            toolCalls: NO_TOOL_CALLS,
          },
          bySession: {},
        }}
      />,
    );
    const summary = screen.getByLabelText(
      /50,000 logical input tokens equals 2,000 fresh input tokens plus 40,000 cache-read tokens plus 8,000 cache-write tokens/,
    );
    expect(summary).toHaveTextContent(
      "Review total50k input2k fresh40k cache read8k cache write→ 2k output",
    );
    expect(summary.getAttribute("aria-label")).toContain(
      "Cache reads and cache writes are subsets of logical input, not additional tokens.",
    );
    expect(summary.getAttribute("aria-label")).toContain(
      "Fresh input equals logical input minus cache reads minus cache writes.",
    );
    expect(summary).toHaveAttribute("tabindex", "0");
  });

  it("resizes vertically by dragging its upper border", () => {
    render(<Console logs={[log("hello")]} usage={EMPTY_USAGE} />);
    const handle = screen.getByRole("separator", {
      name: "Resize activity log",
    });
    const consoleElement = handle.parentElement;

    fireEvent.pointerDown(handle, { button: 0, clientY: 300 });
    fireEvent.pointerMove(document, { clientY: 200 });
    fireEvent.pointerUp(document);

    expect(consoleElement).toHaveStyle({ height: "340px" });
    expect(document.body.style.cursor).toBe("");
    expect(document.body.style.userSelect).toBe("");
  });

  it("supports keyboard resizing from the upper border", () => {
    render(<Console logs={[log("hello")]} usage={EMPTY_USAGE} />);
    const handle = screen.getByRole("separator", {
      name: "Resize activity log",
    });
    const consoleElement = handle.parentElement;

    fireEvent.keyDown(handle, { key: "ArrowUp" });
    expect(consoleElement).toHaveStyle({ height: "248px" });
    fireEvent.keyDown(handle, { key: "Home" });
    expect(consoleElement).toHaveStyle({ height: "160px" });
  });

  it("shows effective request settings and reveals the prompt for a selected session", async () => {
    const user = userEvent.setup();
    render(
      <Console
        logs={[
          {
            ...log("LLM request", "info", 7),
            label: "LLM PDF extraction",
            request: REQUEST,
          },
        ]}
        usage={EMPTY_USAGE}
      />,
    );

    await chooseCall(user, "LLM PDF extraction · Claude");
    const details = screen.getByRole("region", { name: "Request details" });
    expect(details).toHaveTextContent("ProviderAnthropic · API connection");
    expect(details).toHaveTextContent("Modelclaude-sonnet-4-6 · Balanced");
    expect(details).toHaveTextContent("Efforthigh");
    expect(details).toHaveTextContent("ToolsRead");
    expect(details).toHaveTextContent("Limits10 min · 32k output");
    expect(details).toHaveTextContent("ContextPDF · Read-only");
    expect(
      screen.queryByText("Transcribe the attached paper."),
    ).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: /Prompt/ }));
    expect(screen.getByText("Return Markdown.")).toBeInTheDocument();
    expect(
      screen.getByText("Transcribe the attached paper."),
    ).toBeInTheDocument();
  });

  it("shows a CLI provider and transport without repeating CLI", async () => {
    const cliRequest: LlmRequestDetails = {
      ...REQUEST,
      provider: "codex",
      provider_label: "Codex",
      transport: "cli",
      model: "gpt-5.6",
    };
    render(
      <Console
        logs={[
          {
            ...log("LLM request · Codex CLI", "info", 8),
            label: "Technical",
            request: cliRequest,
          },
        ]}
        usage={{
          total: {
            input: 50_000,
            output: 2_000,
            cached: 40_000,
            cacheWrite: 8_000,
            modelRoundTrips: 7,
            toolCalls: {
              text_file: 3,
              image: 1,
              web: 2,
              shell_or_other: 0,
              unknown: 1,
            },
          },
          bySession: {
            8: {
              input: 50_000,
              output: 2_000,
              cached: 40_000,
              cacheWrite: 8_000,
              modelRoundTrips: 7,
              toolCalls: {
                text_file: 3,
                image: 1,
                web: 2,
                shell_or_other: 0,
                unknown: 1,
              },
            },
          },
        }}
      />,
    );

    await userEvent
      .setup()
      .click(screen.getByRole("combobox", { name: "Model call" }));
    const calls = screen.getByRole("listbox");
    expect(calls).toHaveTextContent("Technical · Codex");
    expect(calls).not.toHaveTextContent("gpt-5.6");
    expect(calls).not.toHaveTextContent("logical input");
    const summary = screen.getByLabelText(/50,000 logical input tokens/);
    expect(summary.getAttribute("aria-label")).not.toContain("tool calls");
    expect(summary.getAttribute("aria-label")).not.toContain(
      "model round trips",
    );

    await userEvent
      .setup()
      .click(screen.getByRole("option", { name: "Technical · Codex" }));
    const details = screen.getByRole("region", { name: "Request details" });
    expect(details).toHaveTextContent("ProviderCodex · Account connection");
    expect(details).not.toHaveTextContent("CLI CLI");
    expect(details).toHaveTextContent(
      "Tokens50k input2k fresh40k cache read8k cache write→ 2k output",
    );
    expect(
      screen.queryByRole("button", { name: "Save" }),
    ).not.toBeInTheDocument();
  });

  it("names who chooses a CLI model instead of a bare default", async () => {
    const chosen: LlmRequestDetails = {
      ...REQUEST,
      provider: "claude",
      provider_label: "Claude Code",
      transport: "cli",
      model: "claude-opus-5-5",
      model_basis: "expected",
      model_chosen_by: "Claude Code",
      effort: "Claude Code default",
    };
    const unknown: LlmRequestDetails = {
      ...chosen,
      model: "",
      model_basis: "unknown",
    };
    const user = userEvent.setup();
    render(
      <Console
        logs={[
          {
            ...log("LLM request · Claude Code CLI", "info", 3),
            label: "Document bundle preparation",
            request: chosen,
          },
          {
            ...log("LLM request · Claude Code CLI", "info", 4),
            label: "Synthesis",
            request: unknown,
          },
        ]}
        usage={EMPTY_USAGE}
      />,
    );

    await chooseCall(user, "Planning the review · Claude");
    let details = screen.getByRole("region", { name: "Request details" });
    expect(details).toHaveTextContent(
      "Modelclaude-opus-5-5 · Claude Code's choice",
    );
    expect(details).toHaveTextContent("EffortClaude Code default");

    await chooseCall(user, "Synthesis · Claude");
    details = screen.getByRole("region", { name: "Request details" });
    expect(details).toHaveTextContent("ModelChosen by Claude Code");
    expect(details).not.toHaveTextContent("Provider default");
  });

  it("names sessions by step, unit, and agent without boilerplate", () => {
    const codex: LlmRequestDetails = {
      ...REQUEST,
      provider: "codex",
      provider_label: "Codex",
    };
    const claudeCode: LlmRequestDetails = {
      ...REQUEST,
      provider: "claude",
      provider_label: "Claude Code",
      transport: "cli",
    };
    const session = (
      id: number,
      label: string,
      request: LlmRequestDetails,
      level = "info",
    ): LogEntry => ({ ...log("LLM request", level, id), label, request });
    render(
      <Console
        logs={[
          session(1, "Step: Document bundle preparation", claudeCode),
          session(2, "Step: Technical [Section 2 · Codex]", codex),
          session(3, "Merge: Technical", claudeCode),
          session(4, "LLM PDF extraction", REQUEST),
          session(5, "Step: Synthesis · usage-limit fallback", codex, "error"),
        ]}
        usage={EMPTY_USAGE}
      />,
    );

    fireEvent.click(screen.getByRole("combobox", { name: "Model call" }));
    expect(
      screen.getAllByRole("option").map((option) => option.textContent),
    ).toEqual([
      "All model calls (5)",
      "Planning the review · Claude",
      "Technical · Section 2 · Codex",
      "Merge · Technical · Claude",
      "LLM PDF extraction · Claude",
      "Synthesis · usage-limit fallback · CodexError",
    ]);
  });

  it("labels bounded request fields when their previews are truncated", async () => {
    const user = userEvent.setup();
    const truncatedRequest: LlmRequestDetails = {
      ...REQUEST,
      prompt: "Task preview…",
      prompt_chars: 48_000,
      prompt_truncated: true,
      system_prompt: "System preview…",
      system_prompt_chars: 24_000,
      system_prompt_truncated: true,
      shared_context: "Context preview…",
      shared_context_chars: 72_000,
      shared_context_truncated: true,
    };
    render(
      <Console
        logs={[
          {
            ...log("LLM request", "info", 9),
            label: "Bounded request",
            request: truncatedRequest,
          },
        ]}
        usage={EMPTY_USAGE}
      />,
    );

    await chooseCall(user, "Bounded request · Claude");
    expect(screen.getByText("Preview truncated")).toBeVisible();
    await user.click(screen.getByRole("button", { name: /Prompt/ }));

    expect(screen.getAllByText("Preview truncated")).toHaveLength(3);
    expect(screen.getByText("System prompt (24,000 characters)")).toBeVisible();
    expect(
      screen.getByText("Shared context (72,000 characters)"),
    ).toBeVisible();
    expect(screen.getByText("Task prompt (48,000 characters)")).toBeVisible();
    expect(
      screen.getByText(/Copy prompt copies only the visible text/),
    ).toBeVisible();
  });

  it("shrinks with the window and the column it shares", () => {
    const logs = [log("Started")];
    const innerHeight = window.innerHeight;
    try {
      render(<Console logs={logs} usage={EMPTY_USAGE} active />);
      const panel = screen.getByTestId("console-panel");
      const handle = screen.getByRole("separator", {
        name: "Resize activity log",
      });
      Object.defineProperty(window, "innerHeight", {
        configurable: true,
        value: 1000,
      });
      fireEvent(window, new Event("resize"));
      fireEvent.keyDown(handle, { key: "End" });
      expect(panel.style.height).toBe("904px");

      Object.defineProperty(window, "innerHeight", {
        configurable: true,
        value: 500,
      });
      fireEvent(window, new Event("resize"));
      expect(panel.style.height).toBe("404px");

      Object.defineProperty(panel.parentElement, "clientHeight", {
        configurable: true,
        value: 300,
      });
      fireEvent(window, new Event("resize"));
      expect(panel.style.height).toBe("204px");
    } finally {
      Object.defineProperty(window, "innerHeight", {
        configurable: true,
        value: innerHeight,
      });
    }
  });
});

it("uses the activity log's Times toggle and a named copy control", async () => {
  const user = userEvent.setup();
  const copy = vi.spyOn(navigator.clipboard, "writeText").mockResolvedValue();
  render(<Console logs={[log("A line to copy")]} usage={EMPTY_USAGE} />);
  const timestamps = screen.getByRole("button", { name: "Times" });
  expect(timestamps).toHaveAttribute("aria-pressed", "false");
  await user.click(timestamps);
  expect(timestamps).toHaveAttribute("aria-pressed", "true");
  await user.click(screen.getByRole("button", { name: "Copy this line" }));
  expect(copy).toHaveBeenCalledWith("A line to copy");
});

it("says when nothing is logged and when a search matches no line", async () => {
  const user = userEvent.setup();
  const { rerender } = render(<Console logs={[]} usage={EMPTY_USAGE} />);
  expect(screen.getByText("Nothing logged yet.")).toBeVisible();
  rerender(<Console logs={[log("apple pie")]} usage={EMPTY_USAGE} />);
  await user.type(
    screen.getByRole("searchbox", { name: "Search activity" }),
    "zebra",
  );
  expect(screen.getByText("No lines match.")).toBeVisible();
});
