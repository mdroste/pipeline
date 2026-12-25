import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useEffect } from "react";
import { describe, expect, it, vi } from "vitest";

import type { EngineStatus } from "../../lib/engineTypes";
import { paddleEngine, makeSettings } from "../../test/settingsFixtures";
import { ExtractionSection } from "./PdfExtractionSettings";
import { chooseOption } from "../../test/selectHelpers";

let engines: EngineStatus[] = [];

vi.mock("../EnginesPanel", () => ({
  default: function EnginesPanel({
    onEngineStatusChange,
  }: {
    onEngineStatusChange?: (engines: EngineStatus[]) => void;
  }) {
    useEffect(() => onEngineStatusChange?.(engines), [onEngineStatusChange]);
    return null;
  },
}));

describe("processor cores setting", () => {
  it("stays hidden where pages are read with llama.cpp", () => {
    engines = [paddleEngine({ installed: true })];
    render(
      <ExtractionSection settings={makeSettings()} setSettings={vi.fn()} />,
    );
    expect(
      screen.queryByRole("combobox", { name: "Processor cores" }),
    ).toBeNull();
  });

  it("saves the chosen number of cores", async () => {
    engines = [
      paddleEngine({ installed: true }),
      paddleEngine({ id: "paddleocr-vl-gpu" }),
    ];
    const setSettings = vi.fn();
    const settings = makeSettings();
    render(<ExtractionSection settings={settings} setSettings={setSettings} />);

    const user = userEvent.setup();
    await user.click(screen.getByText("Full Parser tuning"));
    await chooseOption(
      user,
      screen.getByRole("combobox", { name: "Processor cores" }),
      "8 cores",
    );

    expect(setSettings).toHaveBeenCalledWith({
      ...settings,
      paddle_cpu_threads: 8,
    });
  });
});

describe("graphics card setting", () => {
  it("stays hidden on platforms without the graphics component", () => {
    engines = [paddleEngine({ installed: true })];
    render(
      <ExtractionSection settings={makeSettings()} setSettings={vi.fn()} />,
    );
    expect(screen.queryByText("Use graphics card")).toBeNull();
  });

  it("turns graphics card recognition off", async () => {
    engines = [
      paddleEngine({ installed: true }),
      paddleEngine({ id: "paddleocr-vl-gpu", installed: true }),
    ];
    const setSettings = vi.fn();
    const settings = makeSettings();
    render(<ExtractionSection settings={settings} setSettings={setSettings} />);

    await userEvent.click(screen.getByText("Full Parser tuning"));
    await userEvent.click(
      screen.getByRole("switch", { name: "Use graphics card" }),
    );

    expect(setSettings).toHaveBeenCalledWith({
      ...settings,
      paddle_use_gpu: false,
    });
  });

  it("allows opting out before any graphics runtime is downloaded", async () => {
    engines = [
      paddleEngine({ installed: true }),
      paddleEngine({ id: "paddleocr-vl-gpu", installed: false }),
    ];
    const settings = makeSettings();
    const setSettings = vi.fn();
    render(<ExtractionSection settings={settings} setSettings={setSettings} />);
    await userEvent.click(screen.getByText("Full Parser tuning"));
    await userEvent.click(
      screen.getByRole("switch", { name: "Use graphics card" }),
    );
    expect(setSettings).toHaveBeenCalledWith({
      ...settings,
      paddle_use_gpu: false,
    });
    expect(screen.getByText(/Requires up to 2 GB/)).toBeInTheDocument();
  });
});

describe("quality labels", () => {
  it("names the Full Parser and labels quality with quiet tags", () => {
    engines = [];
    const { container } = render(
      <ExtractionSection settings={makeSettings()} setSettings={vi.fn()} />,
    );
    expect(screen.getByText("Best quality")).toHaveClass("ui-tag");
    expect(
      screen.getByRole("radio", { name: "Full Parser — Best quality" }),
    ).toBeInTheDocument();
    expect(container.textContent).not.toMatch(/PaddleOCR/);
    expect(container.innerHTML).not.toMatch(
      /emerald|green-|teal|lime-|uppercase/,
    );
  });

  it("keeps the extraction cache switch with the PDF settings", async () => {
    engines = [];
    const setSettings = vi.fn();
    const settings = makeSettings();
    render(<ExtractionSection settings={settings} setSettings={setSettings} />);
    await userEvent.click(
      screen.getByRole("switch", { name: "Reuse earlier PDF extractions" }),
    );
    expect(setSettings).toHaveBeenCalledWith({
      ...settings,
      reuse_pdf_extraction_cache: !settings.reuse_pdf_extraction_cache,
    });
  });
});
