import { expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import ProviderLimitBanner from "./ProviderLimitBanner";

vi.mock("../lib/platform", () => ({ isMac: true }));

it("explains a blocked fallback without promising a switch", () => {
  render(
    <ProviderLimitBanner
      notices={[
        {
          pass_key: "review",
          label: "Review",
          provider: "claude",
          message: "Subscription calls cannot fall back to API billing.",
          status: "fallback_blocked",
          fallback_provider: "codex",
          fallback_model: null,
        },
      ]}
      onOpenSettings={vi.fn()}
    />,
  );
  expect(screen.getByRole("alert")).toHaveTextContent(
    "No backup call was attempted",
  );
  expect(screen.getByRole("alert")).toHaveTextContent(
    "Subscription calls cannot fall back to API billing",
  );
  expect(screen.getByRole("alert")).not.toHaveTextContent("Switching");
});

it("drags the macOS window from the banner row without capturing its button", () => {
  render(
    <ProviderLimitBanner
      notices={[
        {
          pass_key: "review",
          label: "Review",
          provider: "claude",
          message: "usage limit",
          status: "exhausted",
          fallback_provider: null,
          fallback_model: null,
        },
      ]}
      onOpenSettings={vi.fn()}
    />,
  );
  // "deep": the row's background drags; Tauri leaves the button's clicks alone.
  expect(screen.getByRole("alert")).toHaveAttribute(
    "data-tauri-drag-region",
    "deep",
  );
  const button = screen.getByRole("button", {
    name: "Backup provider settings",
  });
  expect(button).not.toHaveAttribute("data-tauri-drag-region");
});

it.each([
  ["codex", "openai-api", "OpenAI API"],
  ["antigravity", "google-api", "Gemini API"],
  ["antigravity", undefined, "Gemini"],
] as const)(
  "names the account that ran out (%s, %s)",
  (provider, connection, name) => {
    render(
      <ProviderLimitBanner
        notices={[
          {
            pass_key: "review",
            label: "Review",
            provider,
            connection,
            message: "usage limit",
            status: "exhausted",
            fallback_provider: null,
            fallback_model: null,
          },
        ]}
        onOpenSettings={vi.fn()}
      />,
    );
    expect(screen.getByRole("alert")).toHaveTextContent(
      `${name} reached its account usage limit`,
    );
  },
);
