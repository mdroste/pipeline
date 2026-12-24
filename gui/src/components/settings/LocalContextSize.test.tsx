import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { makeSettings } from "../../test/settingsFixtures";
import { LocalProviderSection } from "./ProviderSettings";

vi.mock("@tauri-apps/plugin-shell", () => ({ open: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(() => new Promise(() => {})),
}));

function show(local_context_tokens?: number) {
  const setSettings = vi.fn();
  render(
    <LocalProviderSection
      settings={{ ...makeSettings(), local_context_tokens }}
      setSettings={setSettings}
      catalogs={{}}
      catalogBlocked={{}}
      catalogLoading={{}}
      discoveryInputChanged={{}}
      loadCatalog={vi.fn()}
    />,
  );
  return setSettings;
}

const control = () => screen.getByRole("combobox", { name: "Context size" });

describe("Context size", () => {
  it("leaves the server’s setting until the researcher chooses a size", () => {
    const setSettings = show();
    expect(control()).toHaveTextContent("Server’s setting");
    fireEvent.click(control());
    fireEvent.click(screen.getByRole("option", { name: "64K tokens" }));
    expect(setSettings).toHaveBeenCalledWith(
      expect.objectContaining({ local_context_tokens: 65_536 }),
    );
  });

  it("keeps a size that was saved another way", () => {
    show(40_960);
    expect(control()).toHaveTextContent("40,960 tokens");
  });
});
