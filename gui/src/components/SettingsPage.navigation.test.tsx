import { describe, it, expect, vi, beforeEach } from "vitest";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { chooseOption, selectValue } from "../test/selectHelpers";
import SettingsPageComponent, { type SettingsSection } from "./SettingsPage";
import { useSyncExternalStore, type ComponentProps } from "react";
import { readAppPreferences } from "../lib/appPreferences";
import { router } from "../lib/router";
import { parserControls, settingsSearchEntries } from "./settings/search";
import {
  findSettingsTarget,
  SECTION_INFO,
  SECTION_ORDER,
  type Section,
} from "./settings/navigation";
// Existing Review behavior tests enter Reviews explicitly after the navigation redesign.
const SettingsPage = (props: ComponentProps<typeof SettingsPageComponent>) => (
  <SettingsPageComponent initialSection="workflow" {...props} />
);
import { makeSettings, paddleEngine } from "../test/settingsFixtures";
import type { EngineStatus } from "../lib/engineTypes";
import type { Settings } from "../lib/settingsTypes";

const invoke = vi.hoisted(() => vi.fn());
const openUrl = vi.hoisted(() => vi.fn());
const confirmDialog = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/plugin-shell", () => ({ open: openUrl }));
vi.mock("./DialogService", () => ({ confirmDialog, notify: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(() => Promise.resolve(() => {})),
}));

import { mockSettingsLoad } from "../test/settingsPageFixtures";

const mockLoad = (
  settings: Settings,
  warnings: string[] = [],
  engines: EngineStatus[] = [],
) => mockSettingsLoad(invoke, settings, warnings, engines);

describe("SettingsPage navigation", () => {
  beforeEach(() => {
    localStorage.clear();
    invoke.mockReset();
    confirmDialog.mockReset();
    openUrl.mockReset();
    openUrl.mockResolvedValue(undefined);
  });

  it("finds Dashboard sources from search and protects an unsaved link on navigation", async () => {
    const user = userEvent.setup();
    mockLoad(makeSettings());
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );
    await user.type(await screen.findByLabelText("Search settings"), "Trello");
    await user.click(
      screen.getByRole("button", { name: /Dashboard sources.+/ }),
    );
    expect(
      await screen.findByRole("heading", { name: "Dashboard sources" }),
    ).toBeVisible();
    const input = await screen.findByLabelText("Source link");
    // Drawn as a Settings card, not a Dashboard card.
    expect(input.closest(".settings-card")).toHaveAttribute(
      "id",
      "dashboard-sources",
    );
    expect(input.closest(".dash-card")).toBeNull();
    expect(screen.getByLabelText("Remember on this computer")).toBeChecked();
    await user.type(input, "example");
    confirmDialog.mockResolvedValue(false);
    await user.click(screen.getByRole("button", { name: "General" }));
    expect(confirmDialog).toHaveBeenCalled();
    expect(input).toBeVisible();
  });

  it("shows each result's section and value in the words on its control", async () => {
    const user = userEvent.setup();
    mockLoad({
      ...makeSettings(),
      max_saved_runs: 0,
      paddle_page_concurrency: 0,
    });
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );
    const search = await screen.findByLabelText("Search settings");
    const result = async (text: string) => {
      await user.clear(search);
      await user.type(search, text);
      return screen.getByRole("status");
    };
    expect(await result("reports to keep")).toHaveTextContent(
      "1 setting found.",
    );
    expect(
      screen.getByRole("button", { name: /Reports to keep/ }),
    ).toHaveTextContent("Reports to keepReviewsNo limit");
    await result("concurrent pages");
    expect(
      screen.getByRole("button", { name: /Concurrent pages/ }),
    ).toHaveTextContent("Concurrent pagesReviewsAutomatic");
    // The Spacing control says Comfortable; its old words still find it.
    await result("interface density");
    expect(screen.getByRole("button", { name: /Spacing/ })).toHaveTextContent(
      "SpacingGeneralComfortable",
    );
  });

  it("keeps account connections in Models and how reviews run in Reviews", async () => {
    mockLoad(makeSettings());
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );
    expect(await screen.findByLabelText("Model calls at once")).toBeVisible();
    // Review models, review history, and the extraction cache are on Reviews.
    expect(
      screen.getByRole("heading", { name: "Review models" }),
    ).toBeVisible();
    expect(screen.getByLabelText("Reports to keep")).toBeInTheDocument();
    expect(
      screen.getByRole("switch", { name: "Reuse earlier PDF extractions" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("switch", {
        name: "Continue after an account usage limit",
      }),
    ).toBeInTheDocument();
    expect(screen.queryByLabelText("Default provider")).not.toBeInTheDocument();
    // Stages with their own model sit under Stage exceptions, closed by default.
    await userEvent.click(screen.getByText("Stage exceptions"));
    for (const label of [
      "Reading the document",
      "Specialist reviewers",
      "Combining reviewer findings",
      "Follow-up steps",
    ])
      await userEvent.click(screen.getAllByText(label)[0]);
    expect(
      screen.getByText("Add a model for a second opinion from each reviewer."),
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        "Choose one model for steps that run one at a time, after the specialist reviewers.",
      ),
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        "Choose one model to combine findings when a specialist reviewer uses more than one provider.",
      ),
    ).toBeVisible();
    expect(
      screen.getByText(
        "Reads the inputs and selects the specialist reviewers.",
      ),
    ).toBeVisible();
    const orientationDefaults = screen.getByRole("group", {
      name: "Reading the document providers",
    });
    const parallelDefaults = screen.getByRole("group", {
      name: "Specialist reviewers providers",
    });
    // Specialist reviewers (with second opinions) come before the exceptions.
    expect(
      parallelDefaults.compareDocumentPosition(orientationDefaults) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    // No engineering words in the default view of the page.
    expect(document.body.textContent).not.toMatch(
      /Document bundle|Parallel steps|Sequential steps|validation batch/,
    );

    await userEvent.click(screen.getByRole("button", { name: "Models" }));
    expect(screen.getByLabelText("Default provider")).toBeVisible();
    expect(screen.getByLabelText("Local API key")).toBeInTheDocument();
    expect(screen.queryByText("Review models")).not.toBeInTheDocument();
    expect(
      screen.queryByLabelText("Model calls at once"),
    ).not.toBeInTheDocument();
    const navigation = screen.getByRole("navigation", {
      name: "Settings categories",
    });
    expect(
      within(navigation)
        .getAllByRole("button")
        .map((item) => item.textContent),
    ).toEqual([
      "General",
      "Models",
      "About you",
      "Conversations",
      "Reviews",
      "Dashboard sources",
      "Data and storage",
      "Notifications",
      "Advanced",
      "About Pipeline",
    ]);
    expect(
      within(navigation).getByRole("button", { name: "Models" }),
    ).toHaveAttribute("aria-current", "page");
    expect(
      screen.queryByRole("radio", { name: /^Selected model/ }),
    ).not.toBeInTheDocument();
    expect(invoke).toHaveBeenCalledWith("get_settings");
  });

  it("gives every section a title and keeps jump links on the page", async () => {
    mockLoad(makeSettings());
    const user = userEvent.setup();
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );
    await screen.findByLabelText("Model calls at once");
    const jump = screen.getByRole("navigation", { name: "Reviews sections" });
    await user.click(
      within(jump).getByRole("button", { name: "Review history" }),
    );
    expect(
      screen.getByRole("heading", { level: 1, name: "Reviews" }),
    ).toBeVisible();
    for (const section of SECTION_ORDER)
      expect(SECTION_INFO[section].title, section).toBeTruthy();
  });

  it("preserves pending edits while moving between providers and workflow defaults", async () => {
    const user = userEvent.setup();
    mockLoad(makeSettings());
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );
    await chooseOption(
      user,
      await screen.findByRole("combobox", { name: "Step time limit" }),
      "30 minutes",
    );
    await user.click(
      within(
        screen.getByRole("navigation", { name: "Settings categories" }),
      ).getByRole("button", { name: "Models" }),
    );
    await user.type(screen.getByLabelText("Local API key"), "test-token");
    await user.click(
      screen.getByRole("button", { name: "Save Local API key" }),
    );
    await user.click(screen.getByRole("button", { name: "Reviews" }));
    expect(
      selectValue(screen.getByRole("combobox", { name: "Step time limit" })),
    ).toBe("1800");
    // One save or two: typing slowly lets the first change save on its own.
    await waitFor(() =>
      expect(
        Object.assign(
          {},
          ...vi
            .mocked(invoke)
            .mock.calls.filter(([command]) => command === "save_settings")
            .map(([, args]) => (args as { settings: object }).settings),
        ),
      ).toEqual({ step_timeout_secs: 1800, local_api_key: "test-token" }),
    );
  });

  it.each([
    ["llm", undefined],
    ["workflow", "workflow-models"],
    ["workflow", "usage-limit-fallback"],
    ["workflow", "review-comparison"],
  ] as const)("opens model settings from %s / %s", async (section, target) => {
    mockLoad(makeSettings());
    const view = render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
        initialSection={section}
        targetId={target}
      />,
    );
    expect(
      await screen.findByRole("heading", { name: "Review models" }),
    ).toBeVisible();

    view.rerender(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
        initialSection="extraction"
      />,
    );

    expect(
      await screen.findByRole("heading", { name: "PDF reading" }),
    ).toBeVisible();
    expect(screen.getByRole("radio", { name: /^Your model\b/ })).toBeVisible();
  });

  it("focuses and scrolls to a requested settings target", async () => {
    const originalScrollIntoView = Object.getOwnPropertyDescriptor(
      HTMLElement.prototype,
      "scrollIntoView",
    );
    const scrollIntoView = vi.fn();
    Object.defineProperty(HTMLElement.prototype, "scrollIntoView", {
      configurable: true,
      value: scrollIntoView,
    });
    try {
      mockLoad(makeSettings());
      render(
        <SettingsPage
          onClose={() => {}}
          theme="light"
          onThemeChange={() => {}}
          initialSection="extraction"
          targetId="paddleocr-local-engine"
          navigationKey={1}
        />,
      );

      const target = await waitFor(() => {
        const element = document.getElementById("paddleocr-local-engine");
        expect(element).not.toBeNull();
        return element as HTMLElement;
      });
      await waitFor(() => {
        expect(scrollIntoView).toHaveBeenCalledWith({ block: "center" });
        expect(target.contains(document.activeElement)).toBe(true);
      });
    } finally {
      if (originalScrollIntoView) {
        Object.defineProperty(
          HTMLElement.prototype,
          "scrollIntoView",
          originalScrollIntoView,
        );
      } else {
        delete (HTMLElement.prototype as Partial<HTMLElement>).scrollIntoView;
      }
    }
  });

  it.each(["subscription", "api"] as const)(
    "offers only search results that exist with OpenAI on %s access",
    async (mode) => {
      const settings = { ...makeSettings(), codex_access_mode: mode };
      mockLoad(settings);
      render(
        <SettingsPage
          onClose={() => {}}
          theme="light"
          onThemeChange={() => {}}
          initialSection="providers"
        />,
      );
      await screen.findByRole("heading", { level: 1 });
      const targets = settingsSearchEntries(
        settings,
        readAppPreferences(),
        "light",
      )
        .filter((entry) => entry.section === "providers")
        .map((entry) => entry.target);
      expect(targets.includes("Reviews connection")).toBe(mode !== "api");
      for (const target of targets)
        expect(findSettingsTarget(target), target).not.toBeNull();
    },
  );

  describe("every search result", () => {
    const sections: Section[] = [
      "general",
      "providers",
      "connections",
      "conversations",
      "workflow",
      "storage",
      "notifications",
      "advanced",
      "pipeline",
    ];
    const graphics = [
      paddleEngine({ installed: true }),
      paddleEngine({ id: "paddleocr-vl-gpu", installed: true }),
    ];
    it.each([
      ["no graphics engine", []],
      ["the graphics engine", graphics],
    ])("lands on a control with %s", async (_name, engines) => {
      for (const section of sections) {
        const settings = makeSettings();
        mockLoad(settings, [], engines);
        const { unmount } = render(
          <SettingsPage
            onClose={() => {}}
            theme="light"
            onThemeChange={() => {}}
            initialSection={section}
          />,
        );
        await screen.findByRole("heading", { level: 1 });
        const targets = settingsSearchEntries(
          settings,
          readAppPreferences(),
          "light",
          parserControls(engines),
        )
          .filter((entry) => entry.section === section)
          .map((entry) => entry.target);
        for (const target of targets)
          await waitFor(() =>
            expect(
              findSettingsTarget(target),
              `${section}: ${target}`,
            ).not.toBeNull(),
          );
        unmount();
      }
    });

    const search = async (engines: EngineStatus[], text: string) => {
      mockLoad(makeSettings(), [], engines);
      render(
        <SettingsPage
          onClose={() => {}}
          theme="light"
          onThemeChange={() => {}}
          initialSection="general"
        />,
      );
      await userEvent.type(
        await screen.findByRole("searchbox", { name: "Search settings" }),
        text,
      );
    };

    it("leaves out controls this machine does not have", async () => {
      await search([paddleEngine({ installed: true })], "graphics");
      await waitFor(() => expect(invoke).toHaveBeenCalledWith("list_engines"));
      await act(async () => {});
      expect(
        screen.queryByRole("button", { name: /Use graphics card/ }),
      ).not.toBeInTheDocument();
      await userEvent.clear(screen.getByRole("searchbox"));
      await userEvent.type(screen.getByRole("searchbox"), "processor cores");
      await act(async () => {});
      expect(
        screen.queryByRole("button", { name: /Processor cores/ }),
      ).not.toBeInTheDocument();
    });

    it("reaches the graphics control from another section", async () => {
      await search(graphics, "graphics");
      await userEvent.click(
        await screen.findByRole("button", { name: /Use graphics card/ }),
      );
      await waitFor(() =>
        expect(
          screen.getByRole("switch", { name: "Use graphics card" }),
        ).toHaveFocus(),
      );
    });

    it("reaches the processor control from another section", async () => {
      await search(
        [paddleEngine({ id: "paddleocr-vl-gpu", installed: false })],
        "processor cores",
      );
      await userEvent.click(
        await screen.findByRole("button", { name: /Processor cores/ }),
      );
      await waitFor(() =>
        expect(
          screen.getByRole("combobox", {
            name: "Processor cores",
          }),
        ).toHaveFocus(),
      );
    });
  });

  describe("a route that changes section while a key is being typed", () => {
    function Routed() {
      const { route, revision } = useSyncExternalStore(
        router.subscribe,
        router.getSnapshot,
      );
      return (
        <SettingsPageComponent
          onClose={() => {}}
          theme="light"
          onThemeChange={() => {}}
          initialSection={
            ((route.page === "settings" && route.section) ||
              "general") as SettingsSection
          }
          navigationKey={revision}
        />
      );
    }
    async function typeKey() {
      mockLoad(makeSettings());
      router.init({ page: "settings", section: "providers" });
      render(<Routed />);
      const key = await screen.findByLabelText("Gemini API key");
      await userEvent.type(key, "sk-unsaved");
      await waitFor(() => expect(key).toHaveValue("sk-unsaved"));
      return key;
    }

    it("stays and restores the route when leaving is declined", async () => {
      confirmDialog.mockResolvedValue(false);
      const key = await typeKey();
      await act(async () => {
        await router.navigate({ page: "settings" });
      });
      await waitFor(() =>
        expect(confirmDialog).toHaveBeenCalledWith(
          expect.any(String),
          expect.objectContaining({
            title: "Discard unsaved changes?",
            confirmLabel: "Discard changes",
            cancelLabel: "Keep editing",
            destructive: true,
          }),
        ),
      );
      await waitFor(() =>
        expect(router.route).toEqual({
          page: "settings",
          section: "providers",
        }),
      );
      expect(screen.getByLabelText("Gemini API key")).toBe(key);
      expect(key).toHaveValue("sk-unsaved");
      expect(confirmDialog).toHaveBeenCalledOnce();
    });

    it("moves on when leaving is accepted", async () => {
      confirmDialog.mockResolvedValue(true);
      await typeKey();
      await act(async () => {
        await router.navigate({ page: "settings", section: "storage" });
      });
      await waitFor(() =>
        expect(screen.queryByLabelText("Gemini API key")).toBeNull(),
      );
      expect(router.route).toEqual({ page: "settings", section: "storage" });
    });
  });

  it("shows essential explanations beside their controls", async () => {
    mockLoad(makeSettings());
    render(
      <SettingsPage
        onClose={() => {}}
        theme="light"
        onThemeChange={() => {}}
      />,
    );
    expect(
      await screen.findByText(
        "Per review. Reviews and automations share 8 in all.",
      ),
    ).toBeVisible();
  });

  it("offers System, Light, Dark, and Custom appearance buttons", async () => {
    mockLoad(makeSettings());
    const onThemeChange = vi.fn();
    const user = userEvent.setup();
    render(
      <SettingsPage
        onClose={() => {}}
        theme="system"
        onThemeChange={onThemeChange}
        initialSection="general"
      />,
    );
    expect(await screen.findByRole("radio", { name: "System" })).toBeChecked();
    await user.click(screen.getByRole("radio", { name: "Dark" }));
    expect(onThemeChange).toHaveBeenCalledWith("dark");
    expect(screen.getByRole("radio", { name: "Custom" })).toBeVisible();
  });
});
