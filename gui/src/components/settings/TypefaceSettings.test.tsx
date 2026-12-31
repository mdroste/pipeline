import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { AppearanceSettings } from "./PreferenceSettings";
import { useAppAppearance } from "../../hooks/useAppAppearance";
import {
  PREFERENCES_KEY,
  readAppPreferences,
  saveAppPreferences,
} from "../../lib/appPreferences";
import { TYPEFACE_OPTIONS } from "../../lib/typefaces";
import { settingsSearchEntries } from "./search";
import { makeSettings } from "../../test/settingsFixtures";
import {
  chooseOption,
  selectOptionLabels,
  selectValue,
} from "../../test/selectHelpers";

function Appearance() {
  useAppAppearance();
  return <AppearanceSettings theme="system" onThemeChange={() => {}} />;
}
beforeEach(() => localStorage.clear());
afterEach(() => {
  vi.restoreAllMocks();
  delete document.documentElement.dataset.typeface;
  document.documentElement.style.fontSize = "";
  delete document.documentElement.dataset.density;
});

it("applies and persists all four choices without changing scale or editor preferences", async () => {
  saveAppPreferences({
    interfaceScale: 110,
    reportScale: 125,
    editorFontSize: 18,
  });
  const user = userEvent.setup();
  const first = render(<Appearance />);
  const select = screen.getByRole("combobox", { name: "Typeface" });
  expect(selectValue(select)).toBe("inter");
  expect(await selectOptionLabels(user, select)).toHaveLength(4);
  for (const { value, label } of TYPEFACE_OPTIONS) {
    await chooseOption(
      user,
      select,
      new RegExp(`^${label.replace(/[+]/g, "\\+")}`),
    );
    expect(document.documentElement.dataset.typeface).toBe(value);
    expect(readAppPreferences()).toMatchObject({
      typeface: value,
      interfaceScale: 110,
      reportScale: 125,
      editorFontSize: 18,
    });
  }
  expect(select).toHaveAccessibleDescription(
    "Source Sans 3 for the interface and Source Serif 4 for reports.",
  );
  first.unmount();
  render(<Appearance />);
  expect(selectValue(screen.getByRole("combobox", { name: "Typeface" }))).toBe(
    "source",
  );
  expect(document.documentElement.dataset.typeface).toBe("source");
  expect(JSON.parse(localStorage.getItem(PREFERENCES_KEY)!)).toMatchObject({
    typeface: "source",
  });
});

it("retains the active typeface and shows the save failure", async () => {
  saveAppPreferences({ typeface: "ibm-plex-sans" });
  const user = userEvent.setup();
  render(<Appearance />);
  vi.spyOn(localStorage, "setItem").mockImplementation(() => {
    throw new Error("full");
  });
  await chooseOption(
    user,
    screen.getByRole("combobox", { name: "Typeface" }),
    /^Source Sans 3/,
  );
  expect(screen.getByRole("alert")).toHaveTextContent(
    "Couldn’t save this preference",
  );
  expect(selectValue(screen.getByRole("combobox", { name: "Typeface" }))).toBe(
    "ibm-plex-sans",
  );
  expect(document.documentElement.dataset.typeface).toBe("ibm-plex-sans");
  expect(readAppPreferences().typeface).toBe("ibm-plex-sans");
});

it("finds typefaces by family name and targets the selector", () => {
  saveAppPreferences({ typeface: "instrument-sans" });
  render(<Appearance />);
  const entry = settingsSearchEntries(
    makeSettings(),
    readAppPreferences(),
    "system",
  ).find((entry) => entry.label === "Typeface")!;
  expect(entry.value).toBe("Instrument Sans");
  for (const { label } of TYPEFACE_OPTIONS)
    expect(entry.keywords).toContain(label);
  expect(
    document.getElementById(entry.target)?.querySelector('[role="combobox"]'),
  ).toBe(screen.getByRole("combobox", { name: "Typeface" }));
});
