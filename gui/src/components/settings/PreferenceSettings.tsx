import {
  NAV_RAIL_MODES,
  useNavRailMode,
  saveNavRailMode,
  type NavRailMode,
} from "../../lib/navRailPreferences";
import { useId, useState } from "react";
import {
  useAppPreferences,
  saveAppPreferences,
  type AppPreferences,
} from "../../lib/appPreferences";
import {
  THEME_OPTIONS,
  themeOption,
  type ThemePreference,
} from "../../lib/theme";
import { openGetStarted } from "../../lib/getStarted";
import { TYPEFACE_OPTIONS, typefaceOption } from "../../lib/typefaces";
import { isMac } from "../../lib/platform";
import Button from "../../ui/Button";
import { SectionHeader, SettingSelect, Toggle } from "./controls";
import { SettingRow, SaveFeedback } from "./SaveState";

export function usePreferenceEditor() {
  const preferences = useAppPreferences();
  const [feedback, setFeedback] = useState<{
    key?: string;
    saved?: boolean;
    error?: string;
  }>({});
  const update = <K extends keyof Omit<AppPreferences, "version">>(
    key: K,
    value: AppPreferences[K],
  ) => {
    try {
      saveAppPreferences({ [key]: value });
      setFeedback({ key, saved: true });
    } catch {
      setFeedback({
        key,
        error:
          "Couldn’t save this preference on this device. Retry in a moment.",
      });
    }
  };
  return { preferences, update, feedback };
}

export function AppearanceSettings({
  theme,
  onThemeChange,
}: {
  theme: ThemePreference;
  onThemeChange: (theme: ThemePreference) => void;
}) {
  const { preferences: p, update, feedback } = usePreferenceEditor();
  const fieldId = useId();
  const sidebar = useNavRailMode();
  const [sidebarError, setSidebarError] = useState("");
  const isCustom = themeOption(theme).colorTheme !== "default";
  const [customMenuOpen, setCustomMenuOpen] = useState(isCustom);
  const showCustomMenu = customMenuOpen || isCustom;
  const [themeError, setThemeError] = useState("");
  const changeTheme = (value: ThemePreference, closeMenu = false) => {
    try {
      onThemeChange(value);
      if (closeMenu) setCustomMenuOpen(false);
      setThemeError("");
    } catch {
      setThemeError("Couldn’t save the theme. Retry in a moment.");
    }
  };
  const scale = (
    key: "interfaceScale" | "reportScale",
    label: string,
    values: number[],
  ) => (
    <>
      <SettingSelect
        id={`${fieldId}-${key}`}
        describedBy={
          key === "reportScale" ? `${fieldId}-${key}-help` : undefined
        }
        label={label}
        value={p[key]}
        onChange={(value) => update(key, value)}
        options={[...new Set([...values, p[key]])]
          .sort((a, b) => a - b)
          .map((value) => ({
            value,
            label: `${value}%${value === 100 ? " · Default" : ""}`,
          }))}
      />
      {feedback.key === key && <SaveFeedback error={feedback.error} />}
    </>
  );
  return (
    <>
      <SectionHeader title="Appearance & reading" />
      <SettingRow
        id="general-preferences"
        label="Appearance"
        description="System follows your device’s appearance using the default colors."
      >
        <div
          className="settings-segmented"
          role="radiogroup"
          aria-label="Appearance"
        >
          {(["system", "light", "dark", "custom"] as const).map((value) => (
            <label
              key={value}
              className={
                (showCustomMenu ? value === "custom" : theme === value)
                  ? "is-selected"
                  : ""
              }
            >
              <input
                type="radio"
                name={`${fieldId}-appearance`}
                value={value}
                checked={showCustomMenu ? value === "custom" : theme === value}
                onChange={() => {
                  if (value === "custom") {
                    setCustomMenuOpen(true);
                    setThemeError("");
                  } else {
                    changeTheme(value, true);
                  }
                }}
              />
              {value[0].toUpperCase() + value.slice(1)}
            </label>
          ))}
        </div>
        {showCustomMenu && (
          <div className="mt-2">
            <SettingSelect
              id={`${fieldId}-custom-theme`}
              label="Custom color scheme"
              value={theme}
              onChange={(value) => changeTheme(value)}
              options={THEME_OPTIONS.map((option) => ({
                value: option.value,
                label: option.label,
                group:
                  option.colorTheme === "default" ? undefined : "Custom themes",
              }))}
            />
          </div>
        )}
        <SaveFeedback error={themeError} />
      </SettingRow>
      <SettingRow
        id="interface-typeface"
        controlId={`${fieldId}-typeface`}
        label="Typeface"
        description={typefaceOption(p.typeface).description}
      >
        <SettingSelect
          id={`${fieldId}-typeface`}
          describedBy={`${fieldId}-typeface-help`}
          label="Typeface"
          value={p.typeface}
          onChange={(value) => update("typeface", typefaceOption(value).value)}
          options={TYPEFACE_OPTIONS.map((option) => ({
            value: option.value,
            label: `${option.label}${option.value === "inter" ? " · Default" : ""}`,
          }))}
        />
        {feedback.key === "typeface" && <SaveFeedback error={feedback.error} />}
      </SettingRow>
      <SettingRow
        id="interface-scale"
        controlId={`${fieldId}-interfaceScale`}
        label="Interface text size"
      >
        {scale("interfaceScale", "Interface text size", [90, 100, 110, 125])}
      </SettingRow>
      <SettingRow
        id="report-scale"
        controlId={`${fieldId}-reportScale`}
        label="Default report text size"
        description="Default for new reports; adjustable while reading."
      >
        {scale(
          "reportScale",
          "Default report text size",
          [85, 100, 110, 125, 150],
        )}
      </SettingRow>
      <SettingRow
        id="sidebar-mode"
        controlId={`${fieldId}-sidebar`}
        label="Sidebar"
      >
        <SettingSelect
          id={`${fieldId}-sidebar`}
          label="Sidebar"
          value={sidebar}
          onChange={(value: NavRailMode) => {
            try {
              saveNavRailMode(value);
              setSidebarError("");
            } catch {
              setSidebarError("Couldn’t save the sidebar preference.");
            }
          }}
          options={NAV_RAIL_MODES}
        />
        {sidebarError && <SaveFeedback error={sidebarError} />}
      </SettingRow>
      <SettingRow
        id="interface-density"
        controlId={`${fieldId}-density`}
        label="Spacing"
      >
        <SettingSelect
          id={`${fieldId}-density`}
          label="Spacing"
          value={p.density}
          onChange={(value) => update("density", value)}
          options={[
            { value: "comfortable", label: "Comfortable" },
            { value: "compact", label: "Compact" },
          ]}
        />
        {feedback.key === "density" && <SaveFeedback error={feedback.error} />}
      </SettingRow>
    </>
  );
}

export function EditorSettings() {
  const { preferences: p, update, feedback } = usePreferenceEditor();
  return (
    <>
      <SectionHeader title="Editor" />
      <SettingRow id="editor-font" label="Editor font size">
        <SettingSelect
          label="Editor font size"
          value={p.editorFontSize}
          onChange={(value) => update("editorFontSize", value)}
          options={Array.from({ length: 14 }, (_, i) => i + 11).map((n) => ({
            value: n,
            label: `${n} px`,
          }))}
        />
        {feedback.key === "editorFontSize" && <SaveFeedback {...feedback} />}
      </SettingRow>
      <div id="editor-wrap" className="settings-anchor">
        <Toggle
          label="Wrap long lines"
          description="Default for new editors; adjustable in each editor."
          checked={p.editorWrap}
          onChange={(value) => update("editorWrap", value)}
        />
        {feedback.key === "editorWrap" && <SaveFeedback {...feedback} />}
      </div>
    </>
  );
}

export function StartupSettings() {
  const { preferences: p, update, feedback } = usePreferenceEditor();
  return (
    <>
      <SectionHeader title="Startup" />
      <SettingRow id="startup-page" label="When Pipeline opens">
        <SettingSelect
          label="When Pipeline opens"
          value={p.startup}
          onChange={(value) => update("startup", value)}
          options={[
            { value: "restore", label: "Continue where I left off" },
            { value: "home", label: "Show Home overview" },
            { value: "dashboard", label: "Show Dashboard" },
          ]}
        />
        <SaveFeedback {...feedback} />
      </SettingRow>
      <SettingRow
        id="guided-setup"
        label="Guided setup"
        description="Connect a model, see what else is ready, and try an example review or project."
      >
        <Button onClick={() => openGetStarted("setup")}>Set up Pipeline</Button>
      </SettingRow>
    </>
  );
}

export function ConversationBehavior() {
  const { preferences: p, update, feedback } = usePreferenceEditor();
  return (
    <>
      <SectionHeader title="Messages" />
      <div id="answer-bubbles" className="settings-anchor">
        <Toggle
          label="Show answer bubbles"
          description="Give assistant answers a softly shaded background and rounded border."
          checked={p.answerBubbles}
          onChange={(value) => update("answerBubbles", value)}
        />
        {feedback.key === "answerBubbles" && <SaveFeedback {...feedback} />}
      </div>
      <SettingRow
        id="send-shortcut"
        label="Send message with"
        description="Shift+Enter starts a new line."
      >
        <SettingSelect
          label="Send message with"
          value={p.sendShortcut}
          onChange={(value) => update("sendShortcut", value)}
          options={[
            { value: "enter", label: "Enter" },
            {
              value: "mod-enter",
              label: `${isMac ? "Command" : "Ctrl"}+Enter`,
            },
          ]}
        />
        {feedback.key === "sendShortcut" && <SaveFeedback {...feedback} />}
      </SettingRow>
      <div id="composer-controls" className="settings-anchor">
        <Toggle
          label="Use one menu for model settings"
          description="Includes the provider, model, thinking level, and tool approvals."
          checked={p.composerControls === "combined"}
          onChange={(value) =>
            update("composerControls", value ? "combined" : "separate")
          }
        />
        {feedback.key === "composerControls" && <SaveFeedback {...feedback} />}
      </div>
    </>
  );
}
