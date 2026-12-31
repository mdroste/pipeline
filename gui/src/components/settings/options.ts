/**
 * The choices of the settings that Settings search also shows a value for, so
 * a search result says the words on the control and never the stored value.
 */
import type { AppPreferences } from "../../lib/appPreferences";
import { isMac } from "../../lib/platform";
import type { Settings } from "../../lib/settingsTypes";
import type { SettingOption } from "./controls";

type Choices<T extends string | number> = readonly SettingOption<T>[];

export const DENSITIES: Choices<AppPreferences["density"]> = [
  { value: "comfortable", label: "Comfortable" },
  { value: "compact", label: "Compact" },
];

export const STARTUP_PAGES: Choices<AppPreferences["startup"]> = [
  { value: "restore", label: "Continue where I left off" },
  { value: "home", label: "Show Home overview" },
  { value: "dashboard", label: "Show Dashboard" },
];

export const SEND_SHORTCUTS: Choices<AppPreferences["sendShortcut"]> = [
  { value: "enter", label: "Enter" },
  { value: "mod-enter", label: `${isMac ? "Command" : "Ctrl"}+Enter` },
];

export const STEP_TIME_LIMITS: Choices<number> = [
  { value: 600, label: "10 minutes" },
  { value: 1200, label: "20 minutes" },
  { value: 1800, label: "30 minutes" },
  { value: 2700, label: "45 minutes · Default" },
  { value: 3600, label: "60 minutes" },
  { value: 7200, label: "120 minutes" },
];

export const EXTRACTION_TIME_LIMITS: Choices<number> = [
  { value: 300, label: "5 minutes" },
  { value: 600, label: "10 minutes" },
  { value: 900, label: "15 minutes" },
  { value: 1800, label: "30 minutes" },
  { value: 2700, label: "45 minutes · Default" },
  { value: 3600, label: "60 minutes" },
  { value: 7200, label: "120 minutes" },
];

/** The lists under Full Parser tuning, by the setting each one changes. */
export const PARSER_CHOICES = {
  paddle_cpu_threads: [
    { value: 1, label: "1 core" },
    { value: 2, label: "2 cores" },
    { value: 4, label: "4 cores · Default" },
    { value: 8, label: "8 cores" },
    { value: 16, label: "16 cores" },
  ],
  paddle_page_concurrency: [
    { value: 0, label: "Automatic · Default" },
    { value: 1, label: "1 page (least memory)" },
    { value: 2, label: "2 pages (faster)" },
    { value: 3, label: "3 pages (needs more memory)" },
    { value: 4, label: "4 pages (fastest)" },
  ],
  paddle_mtmd_batch_tokens: [
    { value: 0, label: "Automatic · Default" },
    { value: 512, label: "512 tokens (less memory)" },
    { value: 1024, label: "1,024 tokens" },
    { value: 2048, label: "2,048 tokens (faster)" },
    { value: 4096, label: "4,096 tokens (most memory)" },
  ],
  paddle_max_output_tokens: [
    { value: 2048, label: "2,048 tokens (shorter pages)" },
    { value: 4096, label: "4,096 tokens · Default" },
    { value: 8192, label: "8,192 tokens (very dense pages)" },
  ],
  paddle_page_retries: [
    { value: 0, label: "No retries" },
    { value: 1, label: "1 retry · Default" },
    { value: 2, label: "2 retries" },
    { value: 3, label: "3 retries" },
  ],
  paddle_flash_attention: [
    { value: "auto", label: "Automatic · Default" },
    { value: "on", label: "On" },
    { value: "off", label: "Off" },
  ],
  paddle_full_layout_threshold: [
    { value: 0.3, label: "0.30 · Default" },
    { value: 0.5, label: "0.50 (fewer regions)" },
    { value: 0.7, label: "0.70 (fewest regions)" },
  ],
  paddle_full_layout_merge_bboxes_mode: [
    { value: "large", label: "Keep outer region · Default" },
    { value: "small", label: "Keep inner region" },
    { value: "union", label: "Keep both" },
  ],
} satisfies {
  [K in keyof Settings]?: Choices<Settings[K] & (string | number)>;
};

/** The words of the current choice, without the note that it is the default. */
export function chosenLabel<T extends string | number>(
  choices: Choices<T>,
  value: T,
): string {
  const chosen = choices.find((choice) => choice.value === value);
  return chosen?.label.replace(" · Default", "") ?? String(value);
}
