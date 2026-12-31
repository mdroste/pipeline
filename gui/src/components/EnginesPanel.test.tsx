import { describe, it, expect, vi, beforeEach } from "vitest";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import EnginesPanel from "./EnginesPanel";
import type { EngineDownloadProgress, EngineStatus } from "../lib/engineTypes";

const invoke = vi.hoisted(() => vi.fn());
const confirmDialog = vi.hoisted(() => vi.fn());
const platform = vi.hoisted(() => ({ isWindows: false }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("../lib/platform", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../lib/platform")>()),
  get isWindows() {
    return platform.isWindows;
  },
}));
vi.mock("./DialogService", () => ({ confirmDialog, notify: vi.fn() }));

type Handler = (event: { payload: unknown }) => void;
const handlers = vi.hoisted(() => new Map<string, Handler>());
const listen = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/event", () => ({
  listen,
}));

function engine(overrides: Partial<EngineStatus> = {}): EngineStatus {
  return {
    id: "paddleocr-vl-parser",
    label: "Full Parser",
    description: "Layout-aware local extraction.",
    installed: false,
    version: "",
    entry_path: "",
    system_path: "",
    est_download_mb: 2900,
    est_disk_mb: 3800,
    managed_stack_mb: 0,
    installing: false,
    install_progress: null,
    ...overrides,
  };
}

describe("EnginesPanel", () => {
  beforeEach(() => {
    invoke.mockReset();
    confirmDialog.mockReset();
    handlers.clear();
    listen.mockReset();
    listen.mockImplementation((name: string, cb: Handler) => {
      handlers.set(name, cb);
      return Promise.resolve(() => handlers.delete(name));
    });
  });

  it("lists engines with an Install button and size estimate", async () => {
    invoke.mockResolvedValue([engine()]);
    render(<EnginesPanel />);
    expect(await screen.findByText("Full Parser")).toBeInTheDocument();
    expect(screen.getByText("Not installed")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: /Install \(~2\.9 GB\)/ }),
    ).toBeInTheDocument();
  });

  it("explains and disables an engine unavailable on this platform", async () => {
    invoke.mockResolvedValue([
      engine({
        id: "paddleocr-vl-parser",
        label: "Full Parser",
        available: false,
        unavailable_reason: "The official runtime has no Intel macOS wheel.",
      }),
    ]);
    render(<EnginesPanel />);
    expect(await screen.findByText("Unavailable")).toBeInTheDocument();
    expect(screen.getByText(/no Intel macOS wheel/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Install/ })).toBeDisabled();
  });

  it("shows installed state with version, disk usage, and Uninstall", async () => {
    invoke.mockResolvedValue([
      engine({ installed: true, version: "3.8.0", managed_stack_mb: 3800 }),
    ]);
    render(<EnginesPanel />);
    expect(await screen.findByText("3.8.0")).toBeInTheDocument();
    expect(screen.getByText(/Disk usage: 3\.8 GB/)).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Uninstall" }),
    ).toBeInTheDocument();
  });

  it("offers an in-place legacy update and refreshes the installed model", async () => {
    let status = engine({
      label: "Full Parser 1.6 (older version)",
      installed: true,
      update_version: "1.8.0",
    });
    invoke.mockImplementation(async (cmd: string) => {
      if (cmd === "list_engines") return [status];
      if (cmd === "install_engine") status = engine({ installed: true });
    });
    render(<EnginesPanel />);
    expect(
      await screen.findByText("Full Parser 1.6 (older version)"),
    ).toBeVisible();
    expect(screen.getByRole("button", { name: "Uninstall" })).toBeEnabled();
    await userEvent.click(
      screen.getByRole("button", { name: "Update to 1.8.0" }),
    );
    expect(invoke).toHaveBeenCalledWith("install_engine", {
      engineId: status.id,
    });
    expect(invoke).not.toHaveBeenCalledWith(
      "uninstall_engine",
      expect.anything(),
    );
    expect(await screen.findByText("Full Parser")).toBeVisible();
    expect(screen.getByRole("button", { name: "Repair" })).toBeVisible();
  });

  it("offers a small page reader update and keeps the parser installed", async () => {
    let status = engine({
      installed: true,
      runtime_update: true,
      est_download_mb: 20,
    });
    invoke.mockImplementation(async (cmd: string) => {
      if (cmd === "list_engines") return [status];
      if (cmd === "install_engine") status = engine({ installed: true });
    });
    render(<EnginesPanel />);
    expect(await screen.findByText("Installed")).toBeVisible();
    expect(screen.getByRole("button", { name: "Uninstall" })).toBeEnabled();
    expect(screen.queryByRole("button", { name: "Repair" })).toBeNull();
    await userEvent.click(
      screen.getByRole("button", { name: "Update (~20 MB)" }),
    );
    expect(invoke).toHaveBeenCalledWith("install_engine", {
      engineId: status.id,
    });
    expect(await screen.findByRole("button", { name: "Repair" })).toBeVisible();
  });

  it("keeps the legacy parser removable after a failed update", async () => {
    const legacy = engine({
      installed: true,
      label: "Full Parser 1.6 (older version)",
      update_version: "1.8.0",
    });
    invoke.mockImplementation(async (cmd: string) => {
      if (cmd === "list_engines") return [legacy];
      if (cmd === "install_engine") throw new Error("Download interrupted");
    });
    confirmDialog.mockResolvedValueOnce(true);
    render(<EnginesPanel />);
    await userEvent.click(
      await screen.findByRole("button", { name: "Update to 1.8.0" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Download interrupted",
    );
    await userEvent.click(screen.getByRole("button", { name: "Uninstall" }));
    expect(confirmDialog).toHaveBeenCalled();
    expect(invoke).toHaveBeenCalledWith("uninstall_engine", {
      engineId: legacy.id,
    });
  });

  it("offers Repair but not Uninstall where removal is not allowed", async () => {
    invoke.mockResolvedValue([engine({ installed: true, version: "3.8.0" })]);
    render(<EnginesPanel allowUninstall={false} />);
    expect(await screen.findByText("3.8.0")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Repair" })).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Uninstall" }),
    ).not.toBeInTheDocument();
  });

  it("describes graphics card recognition apart from the parser on Windows", async () => {
    platform.isWindows = true;
    try {
      invoke.mockResolvedValue([
        engine(),
        engine({
          id: "paddleocr-vl-gpu",
          label: "Graphics card recognition",
          description: "Downloads graphics card support and its model.",
        }),
      ]);
      render(<EnginesPanel />);
      expect(
        await screen.findByText(
          "Downloads graphics card support and its model.",
        ),
      ).toBeVisible();
      expect(screen.getAllByText(/up to 2 GB extra/)).toHaveLength(1);
      // The parser's own description names its model.
      expect(screen.queryByText("Layout-aware local extraction.")).toBeNull();
    } finally {
      platform.isWindows = false;
    }
  });

  it("refreshes automatic GPU setup and preserves a successful CPU parser", async () => {
    const gpu = engine({
      id: "paddleocr-vl-gpu",
      label: "Graphics card recognition",
    });
    let current = [engine({ installed: true }), gpu];
    invoke.mockImplementation(() => Promise.resolve(current));
    render(<EnginesPanel />);
    await screen.findByText("Graphics card recognition");
    current = [engine({ installed: true }), { ...gpu, installing: true }];
    await act(async () => handlers.get("engines:changed")!({ payload: {} }));
    expect(screen.getByRole("button", { name: "Stop" })).toBeVisible();
    expect(screen.getByRole("button", { name: "Repair" })).toBeDisabled();
    current = [
      engine({ installed: true }),
      {
        ...gpu,
        setup_message:
          "No supported graphics card was found. The parser uses the processor.",
      },
    ];
    await act(async () => handlers.get("engines:changed")!({ payload: {} }));
    expect(
      await screen.findByText(/No supported graphics card was found/),
    ).toBeVisible();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.getByRole("button", { name: "Repair" })).toBeEnabled();
  });

  it("surfaces an engine-list failure and retries it", async () => {
    let listAttempts = 0;
    invoke.mockImplementation((cmd: string) => {
      if (cmd === "list_engines") {
        listAttempts += 1;
        return listAttempts === 1
          ? Promise.reject(new Error("engine catalog unavailable"))
          : Promise.resolve([engine()]);
      }
      return Promise.resolve();
    });
    const user = userEvent.setup();
    render(<EnginesPanel />);

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Couldn’t check the Full Parser. engine catalog unavailable",
    );
    await user.click(screen.getByRole("button", { name: "Retry" }));

    expect(await screen.findByText("Full Parser")).toBeVisible();
    await waitFor(() =>
      expect(
        screen.queryByText(/engine catalog unavailable/),
      ).not.toBeInTheDocument(),
    );
  });

  it("surfaces a failure to open the Pipeline data folder", async () => {
    invoke.mockImplementation((cmd: string) => {
      if (cmd === "list_engines") return Promise.resolve([engine()]);
      if (cmd === "open_pipeline_dir") {
        return Promise.reject(new Error("shell integration unavailable"));
      }
      return Promise.resolve();
    });
    const user = userEvent.setup();
    render(<EnginesPanel />);

    await screen.findByText("Full Parser");
    await user.click(screen.getByRole("button", { name: "~/.pipeline/" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Couldn’t open ~/.pipeline/. shell integration unavailable",
    );
  });

  it("install click invokes install_engine and streams phases and log lines", async () => {
    let resolveInstall!: () => void;
    invoke.mockImplementation((cmd: string) => {
      if (cmd === "list_engines") return Promise.resolve([engine()]);
      if (cmd === "install_engine")
        return new Promise<void>((r) => {
          resolveInstall = r;
        });
      return Promise.resolve();
    });
    render(<EnginesPanel />);
    await userEvent.click(
      await screen.findByRole("button", { name: /Install/ }),
    );
    expect(invoke).toHaveBeenCalledWith("install_engine", {
      engineId: "paddleocr-vl-parser",
    });

    // While installing: steps update from events, log lines stream.
    act(() => {
      handlers.get("engines:phase")!({
        payload: {
          engine: "paddleocr-vl-parser",
          phase: "models",
          status: "running",
        },
      });
      handlers.get("engines:log")!({
        payload: { line: "Downloading model weights..." },
      });
    });
    expect(
      await screen.findByText("Downloading model weights..."),
    ).toBeInTheDocument();
    expect(screen.getByText("Layout model").closest("li")).toHaveAttribute(
      "aria-current",
      "step",
    );
    expect(screen.getByText("Installing the layout model…")).toBeVisible();
    expect(screen.getByRole("button", { name: "Stop" })).toBeInTheDocument();

    await act(async () => {
      resolveInstall();
    });
    // After completion the list refreshes.
    await waitFor(() =>
      expect(
        invoke.mock.calls.filter(([command]) => command === "list_engines"),
      ).toHaveLength(2),
    );
  });

  async function startInstall() {
    invoke.mockImplementation((cmd: string) => {
      if (cmd === "list_engines") return Promise.resolve([engine()]);
      if (cmd === "install_engine") return new Promise(() => {});
      return Promise.resolve();
    });
    render(<EnginesPanel />);
    await userEvent.click(
      await screen.findByRole("button", { name: /Install/ }),
    );
  }

  function emitDownload(
    download: Partial<EngineDownloadProgress> | null,
  ): void {
    act(() => {
      handlers.get("engines:download")!({
        payload: {
          download: download && {
            label: "llama.cpp runtime",
            received_bytes: 0,
            total_bytes: null,
            bytes_per_second: 0,
            retrying: false,
            ...download,
          },
        },
      });
    });
  }

  it("shows the size, speed, and time left of the current download", async () => {
    await startInstall();

    emitDownload({
      received_bytes: 412_000_000,
      total_bytes: 936_000_000,
      bytes_per_second: 8_400_000,
    });

    const bar = screen.getByRole("progressbar", {
      name: "Downloading llama.cpp runtime",
    });
    expect(bar).toHaveAttribute("aria-valuenow", "44");
    expect(screen.getByText("44%")).toBeVisible();
    expect(
      screen.getByText("412 MB of 936 MB · 8.4 MB/s · about 2 min left"),
    ).toBeVisible();

    emitDownload(null);
    expect(screen.queryByText("44%")).toBeNull();
  });

  it("keeps an unknown-size download indeterminate", async () => {
    await startInstall();

    emitDownload({ received_bytes: 25_000_000, bytes_per_second: 500_000 });

    expect(screen.getByRole("progressbar")).not.toHaveAttribute(
      "aria-valuenow",
    );
    expect(screen.getByText("25 MB · 500 KB/s")).toBeVisible();
  });

  it("explains a dropped connection while it reconnects", async () => {
    await startInstall();

    emitDownload({
      received_bytes: 1_250_000_000,
      total_bytes: 2_000_000_000,
      retrying: true,
    });

    expect(
      screen.getByText(
        "Connection interrupted. Reconnecting and continuing from 1.3 GB.",
      ),
    ).toBeVisible();
  });

  it("keeps the installer log collapsed until it is requested", async () => {
    await startInstall();
    act(() => {
      handlers.get("engines:log")!({ payload: { line: "Verified runtime" } });
    });

    const line = screen.getByText("Verified runtime");
    expect(line).not.toBeVisible();

    await userEvent.click(screen.getByText("Show details"));

    expect(line).toBeVisible();
  });

  it("restores an in-progress install after the panel is remounted", async () => {
    let listRequests = 0;
    invoke.mockImplementation((cmd: string) => {
      if (cmd === "list_engines") {
        listRequests += 1;
        return Promise.resolve([
          listRequests === 1
            ? engine()
            : engine({
                installing: true,
                install_progress: {
                  engine_id: "paddleocr-vl-parser",
                  phases: { recognition: "running" },
                  log_lines: ["Downloading model weights in the background..."],
                  download: {
                    label: "PaddleOCR-VL Q8 model",
                    received_bytes: 500_000_000,
                    total_bytes: 1_000_000_000,
                    bytes_per_second: 0,
                    retrying: false,
                  },
                },
              }),
        ]);
      }
      if (cmd === "install_engine") return new Promise(() => {});
      return Promise.resolve();
    });

    const firstView = render(<EnginesPanel />);
    await userEvent.click(
      await screen.findByRole("button", { name: /Install/ }),
    );
    firstView.unmount();

    render(<EnginesPanel />);

    expect(
      await screen.findByRole("progressbar", {
        name: "Downloading PaddleOCR-VL Q8 model",
      }),
    ).toHaveAttribute("aria-valuenow", "50");
    expect(
      screen.getByText(
        "Installation continues in the background if you leave this page.",
      ),
    ).toHaveAttribute("role", "status");
    expect(screen.getByRole("button", { name: "Stop" })).toBeEnabled();
    expect(
      invoke.mock.calls.filter(([command]) => command === "install_engine"),
    ).toHaveLength(1);
  });

  it("polls an inherited install until it ends and then shows the result", async () => {
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
    try {
      const running = engine({
        installing: true,
        install_progress: {
          engine_id: "paddleocr-vl-parser",
          phases: { runtime: "done", packages: "done", models: "running" },
          log_lines: ["Downloading model weights in the background..."],
        },
      });
      let status = running;
      invoke.mockImplementation((cmd: string) =>
        cmd === "list_engines" ? Promise.resolve([status]) : Promise.resolve(),
      );
      const onSystemChange = vi.fn();
      const onEngineStatusChange = vi.fn();
      render(
        <EnginesPanel
          onSystemChange={onSystemChange}
          onEngineStatusChange={onEngineStatusChange}
        />,
      );
      expect(await screen.findByRole("button", { name: "Stop" })).toBeEnabled();

      status = engine({ installed: true, version: "3.8.0" });
      await act(() => vi.advanceTimersByTimeAsync(2500));

      expect(await screen.findByText("3.8.0")).toBeVisible();
      expect(screen.queryByRole("button", { name: "Stop" })).toBeNull();
      expect(onSystemChange).toHaveBeenCalledTimes(1);
      expect(onEngineStatusChange).toHaveBeenLastCalledWith([status]);
      const polls = invoke.mock.calls.length;
      await act(() => vi.advanceTimersByTimeAsync(10000));
      expect(invoke.mock.calls).toHaveLength(polls);
    } finally {
      vi.useRealTimers();
    }
  });

  it("reports an inherited install that ended without installing", async () => {
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
    try {
      let status = engine({ installing: true });
      invoke.mockImplementation((cmd: string) =>
        cmd === "list_engines" ? Promise.resolve([status]) : Promise.resolve(),
      );
      render(<EnginesPanel />);
      await screen.findByRole("button", { name: "Stop" });
      status = engine();
      await act(() => vi.advanceTimersByTimeAsync(2500));
      expect(await screen.findByRole("alert")).toHaveTextContent(
        "Couldn’t finish installing Full Parser.",
      );
      expect(
        screen.getByRole("button", { name: /Install \(~2\.9 GB\)/ }),
      ).toBeEnabled();
    } finally {
      vi.useRealTimers();
    }
  });

  it("cancel button invokes cancel_engine_install", async () => {
    invoke.mockImplementation((cmd: string) => {
      if (cmd === "list_engines") return Promise.resolve([engine()]);
      if (cmd === "install_engine") return new Promise(() => {});
      return Promise.resolve();
    });
    render(<EnginesPanel />);
    await userEvent.click(
      await screen.findByRole("button", { name: /Install/ }),
    );
    await userEvent.click(screen.getByRole("button", { name: "Stop" }));
    expect(invoke).toHaveBeenCalledWith("cancel_engine_install");
  });

  it("surfaces a failed engine cancellation", async () => {
    invoke.mockImplementation((cmd: string) => {
      if (cmd === "list_engines") return Promise.resolve([engine()]);
      if (cmd === "install_engine") return new Promise(() => {});
      if (cmd === "cancel_engine_install") {
        return Promise.reject(new Error("cancellation channel unavailable"));
      }
      return Promise.resolve();
    });
    const user = userEvent.setup();
    render(<EnginesPanel />);
    await user.click(await screen.findByRole("button", { name: /Install/ }));
    await user.click(screen.getByRole("button", { name: "Stop" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Couldn’t stop the install. cancellation channel unavailable",
    );
  });

  it("shows the error when an install fails", async () => {
    invoke.mockImplementation((cmd: string) => {
      if (cmd === "list_engines") return Promise.resolve([engine()]);
      if (cmd === "install_engine")
        return Promise.reject("Not enough disk space");
      return Promise.resolve();
    });
    render(<EnginesPanel />);
    await userEvent.click(
      await screen.findByRole("button", { name: /Install/ }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Not enough disk space",
    );
  });

  it("keeps the failed step and log visible after an install fails", async () => {
    let failInstall!: (reason: string) => void;
    invoke.mockImplementation((cmd: string) => {
      if (cmd === "list_engines") return Promise.resolve([engine()]);
      if (cmd === "install_engine")
        return new Promise((_, reject) => {
          failInstall = reject;
        });
      return Promise.resolve();
    });
    render(<EnginesPanel />);
    await userEvent.click(
      await screen.findByRole("button", { name: /Install/ }),
    );
    act(() => {
      handlers.get("engines:phase")!({
        payload: {
          engine: "paddleocr-vl-parser",
          phase: "recognition",
          status: "failed",
        },
      });
      handlers.get("engines:log")!({ payload: { line: "github.com: 404" } });
    });

    await act(async () => failInstall("llama.cpp runtime download failed"));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "llama.cpp runtime download failed",
    );
    expect(screen.getByText("OCR model").closest("li")).toHaveClass(
      "text-danger",
    );
    expect(screen.getByText("Show details")).toBeVisible();
    expect(screen.queryByRole("progressbar")).toBeNull();
  });

  it("describes a running uninstall without install progress", async () => {
    invoke.mockImplementation((cmd: string) => {
      if (cmd === "list_engines")
        return Promise.resolve([engine({ installed: true })]);
      if (cmd === "uninstall_engine") return new Promise(() => {});
      return Promise.resolve();
    });
    confirmDialog.mockResolvedValueOnce(true);
    render(<EnginesPanel />);
    await userEvent.click(
      await screen.findByRole("button", { name: "Uninstall" }),
    );

    expect(await screen.findByRole("status")).toHaveTextContent(
      "Removing Full Parser…",
    );
    expect(screen.queryByRole("progressbar")).toBeNull();
  });

  it("repairs an installed parser through the installer", async () => {
    invoke.mockImplementation((cmd: string) => {
      if (cmd === "list_engines")
        return Promise.resolve([engine({ installed: true })]);
      return Promise.resolve();
    });
    render(<EnginesPanel />);
    await userEvent.click(
      await screen.findByRole("button", { name: "Repair" }),
    );
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("install_engine", {
        engineId: "paddleocr-vl-parser",
      }),
    );
    expect(confirmDialog).not.toHaveBeenCalled();
    expect(await screen.findByText(/is checked and ready/)).toBeInTheDocument();
  });

  it("offers Repair and Uninstall for a damaged parser", async () => {
    let damaged = true;
    invoke.mockImplementation((command: string) => {
      if (command === "install_engine") damaged = false;
      return Promise.resolve([engine({ installed: !damaged, damaged })]);
    });
    render(<EnginesPanel />);
    expect(await screen.findByText("Damaged")).toBeVisible();
    expect(screen.queryByText("Not installed")).toBeNull();
    expect(screen.queryByRole("button", { name: /Install/ })).toBeNull();
    expect(screen.getByRole("button", { name: "Uninstall" })).toBeEnabled();
    await userEvent.click(screen.getByRole("button", { name: "Repair" }));
    expect(invoke).toHaveBeenCalledWith("install_engine", {
      engineId: "paddleocr-vl-parser",
    });
    expect(
      await screen.findByText("Full Parser is checked and ready."),
    ).toBeVisible();
    expect(await screen.findByText("Installed")).toBeVisible();
  });

  it("shows why a repair failed and offers it again", async () => {
    invoke.mockImplementation((cmd: string) => {
      if (cmd === "list_engines")
        return Promise.resolve([engine({ installed: true })]);
      if (cmd === "install_engine") return Promise.reject("Disk full");
      return Promise.resolve();
    });
    render(<EnginesPanel />);
    await userEvent.click(
      await screen.findByRole("button", { name: "Repair" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent("Disk full");
    expect(screen.queryByText(/is checked and ready/)).not.toBeInTheDocument();
    expect(
      await screen.findByRole("button", { name: "Repair" }),
    ).toBeInTheDocument();
  });

  it("disables a repair for an engine unavailable here", async () => {
    invoke.mockResolvedValue([
      engine({
        installed: true,
        available: false,
        unavailable_reason: "Not on this computer",
      }),
    ]);
    render(<EnginesPanel />);
    expect(
      await screen.findByRole("button", { name: "Repair" }),
    ).toBeDisabled();
  });

  it("uninstall asks for confirmation and skips when declined", async () => {
    invoke.mockResolvedValue([engine({ installed: true, version: "3.8.0" })]);
    confirmDialog.mockResolvedValueOnce(false);
    render(<EnginesPanel />);
    await userEvent.click(
      await screen.findByRole("button", { name: "Uninstall" }),
    );
    expect(confirmDialog).toHaveBeenCalled();
    expect(invoke).not.toHaveBeenCalledWith(
      "uninstall_engine",
      expect.anything(),
    );
  });

  it("uninstall proceeds when confirmed", async () => {
    invoke.mockImplementation((cmd: string) => {
      if (cmd === "list_engines")
        return Promise.resolve([engine({ installed: true })]);
      return Promise.resolve();
    });
    confirmDialog.mockResolvedValueOnce(true);
    render(<EnginesPanel />);
    await userEvent.click(
      await screen.findByRole("button", { name: "Uninstall" }),
    );
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("uninstall_engine", {
        engineId: "paddleocr-vl-parser",
      }),
    );
  });

  it("fails closed and cleans partial registrations when a listener is unavailable", async () => {
    const cleanup = vi.fn();
    let registration = 0;
    listen.mockImplementation(() => {
      registration += 1;
      return registration === 1
        ? Promise.resolve(cleanup)
        : Promise.reject(new Error("event permission denied"));
    });
    invoke.mockImplementation((cmd: string) => {
      if (cmd === "list_engines") return Promise.resolve([engine()]);
      return Promise.resolve();
    });
    render(<EnginesPanel />);

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "event permission denied",
    );
    expect(cleanup).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("button", { name: /Install/ })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Retry" })).toBeEnabled();
  });
});

describe("EnginesPanel styling", () => {
  beforeEach(() => {
    invoke.mockReset();
    listen.mockReset();
    listen.mockImplementation(() => Promise.resolve(() => {}));
  });

  it("uses sentence-case status labels and no blue text", async () => {
    invoke.mockImplementation((cmd: string) =>
      cmd === "list_engines"
        ? Promise.resolve([engine({ installing: true })])
        : Promise.resolve(),
    );
    const { container } = render(<EnginesPanel />);
    expect(
      await screen.findByText(/Installation continues in the background/),
    ).toBeVisible();
    expect(screen.getByText("Not installed")).toBeVisible();
    expect(container.innerHTML).not.toMatch(/blue-|uppercase/);
  });
});
