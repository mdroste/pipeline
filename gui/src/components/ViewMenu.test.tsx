import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, it } from "vitest";
import ViewMenu from "./ViewMenu";
import { readAppPreferences, saveAppPreferences } from "../lib/appPreferences";
beforeEach(() => localStorage.clear());
it("shows current global choices and resets only sidebar and density defaults", () => {
  localStorage.setItem("pipeline.ui.navRailMode", "expanded");
  saveAppPreferences({
    density: "compact",
    interfaceScale: 125,
    reportScale: 120,
    editorWrap: true,
  });
  render(<ViewMenu />);
  fireEvent.click(screen.getByRole("button", { name: "View" }));
  expect(
    screen.getByRole("menuitemradio", { name: "Expanded" }),
  ).toHaveAttribute("aria-checked", "true");
  expect(
    screen.getByRole("menuitemradio", { name: "Compact" }),
  ).toHaveAttribute("aria-checked", "true");
  fireEvent.click(
    screen.getByRole("menuitem", { name: "Reset view defaults" }),
  );
  expect(localStorage.getItem("pipeline.ui.navRailMode")).toBe("auto");
  expect(readAppPreferences()).toMatchObject({
    density: "comfortable",
    interfaceScale: 125,
    reportScale: 120,
    editorWrap: true,
  });
});
