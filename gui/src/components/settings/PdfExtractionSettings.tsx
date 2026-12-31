import { useCallback, useState } from "react";

import type { EngineStatus } from "../../lib/engineTypes";
import type { Settings } from "../../lib/settingsTypes";
import { PDF_METHODS } from "../../lib/pdfMethods";
import Fold from "../../ui/Fold";
import Radio from "../../ui/Radio";
import SectionHeading from "../../ui/SectionHeading";
import SettingRow from "../../ui/SettingRow";
import Tag from "../../ui/Tag";

import EnginesPanel from "../EnginesPanel";
import {
  NO_PARSER_CONTROLS,
  parserControls,
  type ParserControls,
} from "./search";

import { SectionHeader, SettingSelect, Toggle } from "./controls";
import { EXTRACTION_TIME_LIMITS, PARSER_CHOICES } from "./options";

/** The methods in order, each with how well it reads a PDF. */
const METHODS = [
  { ...PDF_METHODS.auto, tag: "Recommended" },
  { ...PDF_METHODS.parser, tag: "Best quality" },
  { ...PDF_METHODS.model, tag: "High quality" },
  { ...PDF_METHODS.text, tag: "Basic quality" },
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
        aria-label={`${choice.label}, ${choice.tag}`}
        checked={settings.pdf_extractor === choice.value}
        onChange={(value) => setSettings({ ...settings, pdf_extractor: value })}
        label={
          <span className="flex flex-wrap items-center gap-x-2 gap-y-1">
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
        title="PDF reading"
        description="LaTeX files are read directly."
      />

      <div className="space-y-4">
        <fieldset className="space-y-1.5">
          <legend className="sr-only">PDF reading method</legend>
          {METHODS.map(method)}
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

        <Fold title="Full Parser tuning">
          <p className="settings-row-description">
            Changes may require PDFs to be read again.
          </p>
          <div>
            <SectionHeading level={3} look="label">
              Speed and memory
            </SectionHeading>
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
              <SettingRow
                label="Processor cores"
                description="More cores leave fewer for other apps. When the graphics card reads pages, this applies to page layout only."
              >
                <SettingSelect
                  label="Processor cores"
                  value={settings.paddle_cpu_threads}
                  onChange={set("paddle_cpu_threads")}
                  options={PARSER_CHOICES.paddle_cpu_threads}
                />
              </SettingRow>
            )}
            <SettingRow
              label="Concurrent pages"
              description="How many pages to read at once. Automatic reads two on Apple Silicon and one on other computers. Each added page uses more memory."
            >
              <SettingSelect
                label="Concurrent pages"
                value={settings.paddle_page_concurrency}
                onChange={set("paddle_page_concurrency")}
                options={PARSER_CHOICES.paddle_page_concurrency}
              />
            </SettingRow>

            <SettingRow
              label="Image batch size"
              description="Larger batches can process page images faster if you have enough GPU memory. OCR quality stays the same."
            >
              <SettingSelect
                label="Image batch size"
                value={settings.paddle_mtmd_batch_tokens}
                onChange={set("paddle_mtmd_batch_tokens")}
                options={PARSER_CHOICES.paddle_mtmd_batch_tokens}
              />
            </SettingRow>

            <SettingRow label="Maximum page output">
              <SettingSelect
                label="Maximum page output"
                value={settings.paddle_max_output_tokens}
                onChange={set("paddle_max_output_tokens")}
                options={PARSER_CHOICES.paddle_max_output_tokens}
              />
            </SettingRow>

            <SettingRow
              label="Page retries"
              description="The parser retries pages with possible extraction errors before reporting a failure."
            >
              <SettingSelect
                label="Page retries"
                value={settings.paddle_page_retries}
                onChange={set("paddle_page_retries")}
                options={PARSER_CHOICES.paddle_page_retries}
              />
            </SettingRow>

            <SettingRow
              label="Flash Attention"
              description="Leave this on Automatic. Turn it off if recognition fails on your GPU."
            >
              <SettingSelect
                label="Flash Attention"
                value={settings.paddle_flash_attention}
                onChange={set("paddle_flash_attention")}
                options={PARSER_CHOICES.paddle_flash_attention}
              />
            </SettingRow>
          </div>
          <div>
            <SectionHeading level={3} look="label">
              Document structure
            </SectionHeading>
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
            <SettingRow label="Layout confidence threshold">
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
                options={PARSER_CHOICES.paddle_full_layout_threshold}
              />
            </SettingRow>
            <Toggle
              label="Remove overlapping regions"
              checked={settings.paddle_full_layout_nms}
              onChange={(v) =>
                setSettings({ ...settings, paddle_full_layout_nms: v })
              }
            />
            <SettingRow label="Overlapping layout boxes">
              <SettingSelect
                label="Overlapping layout boxes"
                value={settings.paddle_full_layout_merge_bboxes_mode}
                onChange={set("paddle_full_layout_merge_bboxes_mode")}
                options={PARSER_CHOICES.paddle_full_layout_merge_bboxes_mode}
              />
            </SettingRow>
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
              checked={settings.paddle_full_merge_tables}
              onChange={(v) =>
                setSettings({ ...settings, paddle_full_merge_tables: v })
              }
            />
            <Toggle
              label="Fix heading levels"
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
              checked={settings.paddle_full_show_formula_numbers}
              onChange={(v) =>
                setSettings({
                  ...settings,
                  paddle_full_show_formula_numbers: v,
                })
              }
            />
          </div>
        </Fold>

        <div>
          <SettingRow
            label="Extraction time limit"
            description="For a whole PDF, including retries. If time runs out, the review stops."
          >
            <SettingSelect
              label="PDF extraction time limit"
              value={settings.pdf_extraction_timeout_secs}
              onChange={set("pdf_extraction_timeout_secs")}
              options={EXTRACTION_TIME_LIMITS}
            />
          </SettingRow>

          <div id="storage-cache" tabIndex={-1} className="settings-anchor">
            <Toggle
              label="Reuse earlier PDF extractions"
              description="Skip extraction when the same PDF was already read with the same settings."
              checked={settings.reuse_pdf_extraction_cache}
              onChange={set("reuse_pdf_extraction_cache")}
            />
          </div>
        </div>
      </div>
    </>
  );
}
