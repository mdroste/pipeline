import { useCallback, useState } from "react";

import type { EngineStatus } from "../../lib/engineTypes";
import type { Settings } from "../../lib/settingsTypes";
import Radio from "../../ui/Radio";
import Tag from "../../ui/Tag";

import EnginesPanel from "../EnginesPanel";
import {
  NO_PARSER_CONTROLS,
  parserControls,
  type ParserControls,
} from "./search";

import {
  SectionHeader,
  Field,
  SettingSelect,
  SubsectionHeader,
  Toggle,
} from "./controls";

const METHODS = [
  {
    value: "auto",
    label: "Automatic",
    tag: "Recommended",
    description:
      "Uses the Full Parser if it’s installed. Otherwise, your selected model reads the PDF.",
  },
  {
    value: "paddleocr-vl-full",
    label: "Full Parser",
    tag: "Best quality",
    description:
      "Reads PDFs on this computer. Keeps reading order, headings, equations, and tables, including tables that span pages.",
  },
  {
    value: "llm",
    label: "Selected model",
    tag: "High quality",
    description:
      "Your selected model reads the PDF in batches. Uses model calls and may add API charges; check equations and tables.",
  },
  {
    value: "pdftotext",
    label: "pdftotext",
    tag: "Basic quality",
    description:
      "The fastest method. It loses page layout and usually loses equations.",
  },
] as const;

export function ExtractionSection({
  settings,
  setSettings,
  onSystemChange,
  knownControls = NO_PARSER_CONTROLS,
}: {
  settings: Settings;
  setSettings: (s: Settings) => void;
  onSystemChange?: () => void;
  /** Lets a search result reach its control before the engine list reloads. */
  knownControls?: ParserControls;
}) {
  const [{ processorCores: gpuListed }, setControls] = useState(knownControls);
  const handleEngineStatusChange = useCallback((engines: EngineStatus[]) => {
    setControls(parserControls(engines));
  }, []);
  const set =
    <K extends keyof Settings>(key: K) =>
    (value: Settings[K]) =>
      setSettings({ ...settings, [key]: value });
  const method = (choice: (typeof METHODS)[number]) => (
    <div
      key={choice.value}
      className={`rounded-ui-md border px-3 py-2.5 ${
        settings.pdf_extractor === choice.value
          ? "border-ink bg-sunken"
          : "border-line hover:border-line-strong"
      }`}
    >
      <Radio
        name="pdf_extractor"
        value={choice.value}
        aria-label={`${choice.label} — ${choice.tag}`}
        checked={settings.pdf_extractor === choice.value}
        onChange={(value) => setSettings({ ...settings, pdf_extractor: value })}
        label={
          <span className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1">
            <span>{choice.label}</span>
            <Tag>{choice.tag}</Tag>
          </span>
        }
        description={choice.description}
      />
    </div>
  );

  return (
    <>
      <SectionHeader
        title="PDF extraction"
        description="Choose how Pipeline reads PDFs. LaTeX files are read directly."
      />

      <div className="space-y-4">
        <fieldset className="space-y-1.5">
          <legend className="ui-field-label mb-1.5">
            PDF extraction method
          </legend>
          {method(METHODS[0])}
          <p className="px-1 pt-2 text-ui-meta font-medium text-ink-muted">
            Manual methods, from best to basic quality
          </p>
          {METHODS.slice(1).map(method)}
        </fieldset>

        <div
          id="paddleocr-local-engine"
          tabIndex={-1}
          className="settings-anchor rounded-ui-md"
        >
          <EnginesPanel
            onSystemChange={onSystemChange}
            onEngineStatusChange={handleEngineStatusChange}
          />
        </div>

        <details className="settings-disclosure">
          <summary>Full Parser tuning</summary>
          <p className="settings-row-description mt-3">
            Changes may require PDFs to be read again.
          </p>
          <div className="space-y-6 pt-5">
            <div className="pl-1 border-l-2 border-line ml-1">
              <SubsectionHeader label="Speed and memory" />
              <div className="space-y-3 pl-4">
                {gpuListed && (
                  <Toggle
                    label="Use graphics card"
                    description="Use a supported graphics card to read pages. Requires up to 2 GB of additional downloads. Turn off to use the CPU."
                    checked={settings.paddle_use_gpu}
                    onChange={(v) =>
                      setSettings({ ...settings, paddle_use_gpu: v })
                    }
                  />
                )}
                {gpuListed && (
                  <Field
                    label="Processor cores"
                    help="CPU cores used to process pages. More cores leave fewer available for other apps."
                  >
                    <SettingSelect
                      label="Processor cores"
                      value={settings.paddle_cpu_threads}
                      onChange={set("paddle_cpu_threads")}
                      options={[
                        { value: 1, label: "1 core" },
                        { value: 2, label: "2 cores" },
                        { value: 4, label: "4 cores (recommended)" },
                        { value: 8, label: "8 cores" },
                        { value: 16, label: "16 cores" },
                      ]}
                    />
                    <details className="mt-2 text-xs text-ink-muted">
                      <summary>CPU and GPU use</summary>
                      <p className="mt-1">
                        When the graphics card reads pages, the CPU-core setting
                        applies to page layout only.
                      </p>
                    </details>
                  </Field>
                )}
                <Field
                  label="Concurrent pages"
                  help="How many pages to read at once. Automatic reads two on Apple Silicon and one on other computers. Each added page uses more memory."
                >
                  <SettingSelect
                    label="Concurrent pages"
                    value={settings.paddle_page_concurrency}
                    onChange={set("paddle_page_concurrency")}
                    options={[
                      { value: 0, label: "Automatic (recommended)" },
                      { value: 1, label: "1 page (least memory)" },
                      { value: 2, label: "2 pages (faster)" },
                      { value: 3, label: "3 pages (needs more memory)" },
                      { value: 4, label: "4 pages (fastest)" },
                    ]}
                  />
                </Field>

                <Field
                  label="Image batch size"
                  help="Larger batches can process page images faster if you have enough GPU memory. OCR quality stays the same."
                >
                  <SettingSelect
                    label="Image batch size"
                    value={settings.paddle_mtmd_batch_tokens}
                    onChange={set("paddle_mtmd_batch_tokens")}
                    options={[
                      { value: 0, label: "Automatic (recommended)" },
                      { value: 512, label: "512 tokens (less memory)" },
                      { value: 1024, label: "1,024 tokens" },
                      { value: 2048, label: "2,048 tokens (faster)" },
                      { value: 4096, label: "4,096 tokens (most memory)" },
                    ]}
                  />
                </Field>

                <Field label="Maximum page output">
                  <SettingSelect
                    label="Maximum page output"
                    value={settings.paddle_max_output_tokens}
                    onChange={set("paddle_max_output_tokens")}
                    options={[
                      { value: 2048, label: "2,048 tokens (shorter pages)" },
                      { value: 4096, label: "4,096 tokens (recommended)" },
                      { value: 8192, label: "8,192 tokens (very dense pages)" },
                    ]}
                  />
                </Field>

                <Field
                  label="Page retries"
                  help="The parser retries pages with possible extraction errors before reporting a failure."
                >
                  <SettingSelect
                    label="Page retries"
                    value={settings.paddle_page_retries}
                    onChange={set("paddle_page_retries")}
                    options={[
                      { value: 0, label: "No retries" },
                      { value: 1, label: "1 retry (recommended)" },
                      { value: 2, label: "2 retries" },
                      { value: 3, label: "3 retries" },
                    ]}
                  />
                </Field>

                <Field
                  label="Flash Attention"
                  help="Leave this on Automatic. Turn it off if recognition fails on your GPU."
                >
                  <SettingSelect
                    label="Flash Attention"
                    value={settings.paddle_flash_attention}
                    onChange={set("paddle_flash_attention")}
                    options={[
                      { value: "auto", label: "Automatic (default)" },
                      { value: "on", label: "On" },
                      { value: "off", label: "Off" },
                    ]}
                  />
                </Field>
              </div>
            </div>

            <div className="pl-1 border-l-2 border-line ml-1">
              <SubsectionHeader label="Document structure" />
              <div className="space-y-3 pl-4">
                <Toggle
                  label="Layout detection and reading order"
                  description="Find the regions on each page and their reading order before reading the text."
                  checked={settings.paddle_full_layout_detection}
                  onChange={(v) =>
                    setSettings({
                      ...settings,
                      paddle_full_layout_detection: v,
                    })
                  }
                />
                <Field label="Layout confidence threshold">
                  <SettingSelect
                    label="Layout confidence threshold"
                    value={settings.paddle_full_layout_threshold}
                    onChange={(value) =>
                      setSettings({
                        ...settings,
                        paddle_full_layout_threshold: value,
                        paddle_full_layout_threshold_version: 1,
                      })
                    }
                    options={[
                      { value: 0.3, label: "0.30 (recommended)" },
                      { value: 0.5, label: "0.50 (fewer regions)" },
                      { value: 0.7, label: "0.70 (fewest regions)" },
                    ]}
                  />
                </Field>
                <Toggle
                  label="Remove overlapping regions"
                  description="Drop duplicate regions before reading their text."
                  checked={settings.paddle_full_layout_nms}
                  onChange={(v) =>
                    setSettings({ ...settings, paddle_full_layout_nms: v })
                  }
                />
                <Field label="Overlapping layout boxes">
                  <SettingSelect
                    label="Overlapping layout boxes"
                    value={settings.paddle_full_layout_merge_bboxes_mode}
                    onChange={set("paddle_full_layout_merge_bboxes_mode")}
                    options={[
                      {
                        value: "large",
                        label: "Keep outer region (recommended)",
                      },
                      { value: "small", label: "Keep inner region" },
                      { value: "union", label: "Keep both" },
                    ]}
                  />
                </Field>
                <Toggle
                  label="Merge split regions"
                  description="Join regions that cross columns or are staggered down the page."
                  checked={settings.paddle_full_merge_layout_blocks}
                  onChange={(v) =>
                    setSettings({
                      ...settings,
                      paddle_full_merge_layout_blocks: v,
                    })
                  }
                />
                <Toggle
                  label="Read text inside images"
                  description="Read labels and other text in figures and images."
                  checked={settings.paddle_full_ocr_image_blocks}
                  onChange={(v) =>
                    setSettings({
                      ...settings,
                      paddle_full_ocr_image_blocks: v,
                    })
                  }
                />
                <Toggle
                  label="Save regions as Markdown"
                  description="Save tables, equations, lists, and other regions as separate Markdown blocks."
                  checked={settings.paddle_full_format_block_content}
                  onChange={(v) =>
                    setSettings({
                      ...settings,
                      paddle_full_format_block_content: v,
                    })
                  }
                />
                <Toggle
                  label="Merge tables across pages"
                  description="Join tables that continue onto the next page."
                  checked={settings.paddle_full_merge_tables}
                  onChange={(v) =>
                    setSettings({ ...settings, paddle_full_merge_tables: v })
                  }
                />
                <Toggle
                  label="Fix heading levels"
                  description="Use consistent heading levels throughout the document."
                  checked={settings.paddle_full_relevel_titles}
                  onChange={(v) =>
                    setSettings({
                      ...settings,
                      paddle_full_relevel_titles: v,
                    })
                  }
                />
                <Toggle
                  label="Keep equation numbers"
                  description="Keep equation numbers in the extracted text."
                  checked={settings.paddle_full_show_formula_numbers}
                  onChange={(v) =>
                    setSettings({
                      ...settings,
                      paddle_full_show_formula_numbers: v,
                    })
                  }
                />
              </div>
            </div>
          </div>
        </details>

        <Field
          label="Extraction time limit"
          help="Time allowed to read a whole PDF, including retries. Independent of the step time limit. If time runs out, the review stops."
        >
          <SettingSelect
            label="PDF extraction time limit"
            value={settings.pdf_extraction_timeout_secs}
            onChange={set("pdf_extraction_timeout_secs")}
            options={[
              { value: 300, label: "5 minutes" },
              { value: 600, label: "10 minutes" },
              { value: 900, label: "15 minutes" },
              { value: 1800, label: "30 minutes" },
              { value: 2700, label: "45 minutes (default)" },
              { value: 3600, label: "60 minutes" },
              { value: 7200, label: "120 minutes" },
            ]}
          />
        </Field>

        <div id="storage-cache" tabIndex={-1} className="settings-anchor">
          <Toggle
            label="Reuse earlier PDF extractions"
            description="Skip extraction when the same PDF was already read with the same settings."
            checked={settings.reuse_pdf_extraction_cache}
            onChange={set("reuse_pdf_extraction_cache")}
          />
        </div>
      </div>
    </>
  );
}
