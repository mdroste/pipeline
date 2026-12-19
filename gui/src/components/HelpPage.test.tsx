import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import HelpPage from "./HelpPage";
import { version as appVersion } from "../../package.json";
import { onGetStartedRequest } from "../lib/getStarted";
import { router } from "../lib/router";
import {
  FLAPPY_HIGH_SCORE_KEY,
  persistFlappyHighScore,
  readFlappyHighScore,
} from "../lib/flappyScore";

const getVersion = vi.hoisted(() => vi.fn());
const openUrl = vi.hoisted(() => vi.fn());

vi.mock("@tauri-apps/api/app", () => ({ getVersion }));
vi.mock("@tauri-apps/plugin-shell", () => ({ open: openUrl }));

describe("HelpPage", () => {
  beforeEach(() => {
    localStorage.clear();
    getVersion.mockReset();
    getVersion.mockResolvedValue(appVersion);
    openUrl.mockReset();
  });

  it("shows the current application version", async () => {
    render(<HelpPage onClose={() => {}} />);
    expect(
      await screen.findByText(`Pipeline ${appVersion}`),
    ).toBeInTheDocument();
  });

  it("uses the standard page header, with Help as its only title", async () => {
    const close = vi.fn();
    const { container } = render(<HelpPage onClose={close} />);
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(
      /^Help$/,
    );
    expect(container.querySelector(".ui-page .ui-page-header")).toBeTruthy();
    expect(container.querySelector(".ui-page-description")).toBeNull();
    expect(
      screen.getByRole("heading", { level: 2, name: "Start here" }),
    ).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Back" }));
    expect(close).toHaveBeenCalledOnce();
    await screen.findByText(`Pipeline ${appVersion}`);
  });

  it("opens the game after the full Konami code and requires a pilot choice", async () => {
    localStorage.setItem(FLAPPY_HIGH_SCORE_KEY, "12");
    const context = {
      arc: vi.fn(),
      beginPath: vi.fn(),
      bezierCurveTo: vi.fn(),
      clearRect: vi.fn(),
      clip: vi.fn(),
      closePath: vi.fn(),
      createLinearGradient: vi.fn(() => ({ addColorStop: vi.fn() })),
      ellipse: vi.fn(),
      fill: vi.fn(),
      fillRect: vi.fn(),
      fillText: vi.fn(),
      lineTo: vi.fn(),
      measureText: vi.fn(() => ({ width: 0 })),
      moveTo: vi.fn(),
      quadraticCurveTo: vi.fn(),
      restore: vi.fn(),
      rotate: vi.fn(),
      save: vi.fn(),
      scale: vi.fn(),
      setTransform: vi.fn(),
      stroke: vi.fn(),
      strokeRect: vi.fn(),
      strokeText: vi.fn(),
      translate: vi.fn(),
    };
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(
      () => context as unknown as CanvasRenderingContext2D,
    );
    render(<HelpPage onClose={() => undefined} />);

    const keys = [
      "ArrowUp",
      "ArrowUp",
      "ArrowDown",
      "ArrowDown",
      "ArrowLeft",
      "ArrowRight",
      "ArrowLeft",
      "ArrowRight",
      "B",
      "A",
    ];
    keys.forEach((key) => fireEvent.keyDown(document, { key }));
    expect(
      screen.queryByRole("dialog", { name: "Flappy Pipeline" }),
    ).not.toBeInTheDocument();

    fireEvent.keyDown(document, { key: "Enter" });
    const dialog = await screen.findByRole("dialog", {
      name: "Flappy Pipeline",
    });
    expect(dialog).toHaveAttribute("aria-modal", "true");
    expect(dialog).toHaveTextContent(/Best\s*12/i);

    const dario = screen.getByRole("button", { name: "Choose DARIO" });
    const sam = screen.getByRole("button", { name: "Choose SAM" });
    expect(dario).toBeInTheDocument();
    expect(screen.queryByText("Dario Amodei")).not.toBeInTheDocument();
    expect(screen.queryByText("Sam Altman")).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Start flight" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByLabelText(/Flappy Pipeline game board/),
    ).not.toBeInTheDocument();

    await userEvent.setup().click(sam);
    expect(
      screen.getByLabelText(/Flappy Pipeline game board.*Ready to play/i),
    ).toBeInTheDocument();
    expect(screen.getByText("SAM")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Start flight" }),
    ).toBeInTheDocument();

    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Change character" }));
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "Choose DARIO" }),
      ).toHaveFocus(),
    );

    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Close Flappy Pipeline" }));
    expect(
      screen.queryByRole("dialog", { name: "Flappy Pipeline" }),
    ).not.toBeInTheDocument();
  });

  it("keeps the larger high score in local storage", () => {
    expect(readFlappyHighScore()).toBe(0);
    expect(persistFlappyHighScore(7, 3)).toBe(7);
    expect(readFlappyHighScore()).toBe(7);
    expect(persistFlappyHighScore(4, 7)).toBe(7);
    expect(readFlappyHighScore()).toBe(7);
  });

  it("walks through Pipeline in six steps, from setup to automation", () => {
    render(<HelpPage onClose={() => undefined} />);

    expect(
      screen.getByText(/reviews your drafts, helps you work on papers/i),
    ).toBeInTheDocument();
    const steps = screen
      .getAllByRole("heading", { level: 3 })
      .map((heading) => heading.textContent);
    expect(steps.slice(0, 6)).toEqual([
      "Connect a model",
      "Review a draft",
      "Read the report",
      "Organize a project",
      "Work with the assistant",
      "Automate repeated work",
    ]);
    expect(
      screen.getByRole("button", { name: /Next\s*Review a draft/ }),
    ).toBeInTheDocument();
    // The reference topics are listed after the guide.
    for (const title of [
      "Customize a review",
      "How Pipeline reads documents",
      "Search and shortcuts",
      "Back up and share",
      "Data & privacy",
      "Troubleshooting",
    ])
      expect(
        screen.getByRole("heading", { level: 3, name: title }),
      ).toBeInTheDocument();
  });

  it("lists the built-in review designs by what they do", () => {
    render(<HelpPage onClose={() => undefined} />);

    for (const name of [
      "Paper Review",
      "Slide Review",
      "Grant Proposal Review",
      "Deslopify",
    ])
      expect(screen.getByText(name, { selector: "dt" })).toBeInTheDocument();
    expect(
      screen.getByText(
        /checks their comments against the paper, and ranks the findings/i,
      ),
    ).toBeInTheDocument();
    expect(
      screen.getByText(/checks their comments against your text and ranks/i),
    ).toBeInTheDocument();
    expect(screen.queryByText(/combines their comments/i)).toBeNull();
    // Every timing option the Automations builder offers.
    expect(screen.getByText("When something happens")).toBeInTheDocument();
    expect(screen.getByText(/Finds formulaic prose/i)).toBeInTheDocument();
    expect(screen.queryByText("Codebase Review")).not.toBeInTheDocument();
    // Researchers see "review design"; workflow is an internal name.
    expect(screen.queryByText(/workflow/i)).not.toBeInTheDocument();
    expect(
      screen.getByRole("heading", { level: 4, name: "Review designs" }),
    ).toBeInTheDocument();
  });

  it("lists each report tab and project area with a plain description", () => {
    render(<HelpPage onClose={() => undefined} />);

    expect(
      screen.getByText(/The models, usage, and quality checks/i),
    ).toBeInTheDocument();
    expect(
      screen.getByText(/Search findings, check evidence, and add notes/i),
    ).toBeInTheDocument();
    expect(
      screen.getByText("Edits the assistant proposed, and version control"),
    ).toBeInTheDocument();
  });

  it("says what each kind of work sends to the chosen provider", () => {
    render(<HelpPage onClose={() => undefined} initialSection="privacy" />);

    expect(
      screen.getByText(/to the provider you\s+chose/i),
    ).toBeInTheDocument();
    expect(
      screen.getByText(/sends its prompt and the material it can read/i),
    ).toBeInTheDocument();
    expect(screen.getByText(/plan and data-use terms/i)).toBeInTheDocument();
    expect(screen.getByText("~/.pipeline/workbench/")).toBeInTheDocument();
    expect(screen.queryByText(/managed ChatGPT/i)).not.toBeInTheDocument();
  });

  it("keeps reference topics closed and opens privacy on request", () => {
    const { unmount } = render(<HelpPage onClose={() => undefined} />);
    const privacy = () =>
      screen
        .getByRole("heading", { level: 3, name: "Data & privacy" })
        .closest("details");
    expect(privacy()).not.toHaveAttribute("open");
    expect(
      screen
        .getByRole("heading", { level: 3, name: "Customize a review" })
        .closest("details"),
    ).not.toHaveAttribute("open");
    unmount();

    render(<HelpPage onClose={() => undefined} initialSection="privacy" />);
    expect(privacy()).toHaveAttribute("open");
    expect(
      screen
        .getByRole("heading", { level: 3, name: "Customize a review" })
        .closest("details"),
    ).not.toHaveAttribute("open");
    expect(
      within(screen.getByRole("navigation", { name: "Help topics" })).getByRole(
        "button",
        { name: "Data & privacy" },
      ),
    ).toHaveAttribute("aria-current", "location");
  });

  it("opens a reference topic from the contents", async () => {
    render(<HelpPage onClose={() => undefined} />);
    const contents = screen.getByRole("navigation", { name: "Help topics" });

    await userEvent
      .setup()
      .click(
        within(contents).getByRole("button", { name: "Back up and share" }),
      );

    expect(
      screen
        .getByRole("heading", { level: 3, name: "Back up and share" })
        .closest("details"),
    ).toHaveAttribute("open");
    expect(
      within(contents).getByRole("button", { name: "Back up and share" }),
    ).toHaveAttribute("aria-current", "location");
  });

  it("filters topics by search, opens matching reference topics, and clears", async () => {
    const user = userEvent.setup();
    render(<HelpPage onClose={() => undefined} />);

    await user.type(
      screen.getByRole("searchbox", { name: "Search Help" }),
      "backup",
    );

    expect(await screen.findByRole("status")).toHaveTextContent(
      "1 topic matches “backup”.",
    );
    const backup = screen
      .getByRole("heading", { level: 3, name: "Back up and share" })
      .closest("details");
    expect(backup).toBeVisible();
    expect(backup).toHaveAttribute("open");
    expect(
      screen.getByRole("heading", {
        level: 3,
        name: "Connect a model",
        hidden: true,
      }),
    ).not.toBeVisible();

    // Hidden topics stay searchable when the query changes.
    const search = screen.getByRole("searchbox", { name: "Search Help" });
    await user.clear(search);
    await user.type(search, "thinking level");
    expect(
      await screen.findByRole("heading", {
        level: 3,
        name: "Work with the assistant",
      }),
    ).toBeVisible();

    await user.click(screen.getByRole("button", { name: "Show all topics" }));
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
    expect(
      screen.getByRole("heading", { level: 3, name: "Connect a model" }),
    ).toBeVisible();
  });

  it("says so when nothing matches, and Escape clears the search", async () => {
    const user = userEvent.setup();
    render(<HelpPage onClose={() => undefined} />);
    const search = screen.getByRole("searchbox", { name: "Search Help" });

    await user.type(search, "zebrafish");
    expect(await screen.findByRole("status")).toHaveTextContent(
      "Nothing in Help matches “zebrafish”.",
    );
    await user.keyboard("{Escape}");
    expect(search).toHaveValue("");
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
  });

  it("starts the setup guide and the sample walkthroughs", async () => {
    const user = userEvent.setup();
    const opened = vi.fn();
    const stop = onGetStartedRequest(opened);
    render(<HelpPage onClose={() => undefined} />);

    await user.click(screen.getByRole("button", { name: /Set up Pipeline/ }));
    await user.click(
      screen.getByRole("button", { name: /See an example review/ }),
    );
    await user.click(
      screen.getByRole("button", { name: /Explore an example project/ }),
    );
    stop();

    expect(opened.mock.calls.map((call) => call[0])).toEqual([
      "setup",
      "example",
      "project-example",
    ]);
  });

  it("navigates to the described page from section links", () => {
    const onNavigate = vi.fn();
    render(<HelpPage onClose={() => undefined} onNavigate={onNavigate} />);

    for (const name of [
      "Go to Home",
      "Start a review",
      "Open Review history",
      "Open Projects",
      "Open Automations",
      "Open Review designer",
      "Open Gallery",
    ])
      fireEvent.click(screen.getByRole("button", { name }));

    expect(onNavigate.mock.calls.map((call) => call[0])).toEqual([
      "home",
      "main",
      "history",
      "project-index",
      "tasks",
      "pipeline",
      "gallery",
    ]);
  });

  it("opens the matching Settings card for each connection", () => {
    const navigate = vi.spyOn(router, "navigate").mockResolvedValue(true);
    render(<HelpPage onClose={() => undefined} onNavigate={vi.fn()} />);

    fireEvent.click(
      screen.getByRole("button", { name: "Open ChatGPT account" }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "Open Anthropic connection" }),
    );
    fireEvent.click(screen.getByRole("button", { name: "Open Local server" }));

    expect(navigate.mock.calls.map((call) => call[0])).toEqual([
      {
        page: "settings",
        section: "providers",
        targetId: "workspace-provider",
      },
      {
        page: "settings",
        section: "providers",
        targetId: "anthropic-provider",
      },
      { page: "settings", section: "providers", targetId: "local-provider" },
    ]);
    navigate.mockRestore();
  });

  it("hides navigation links when no navigator is provided", () => {
    render(<HelpPage onClose={() => undefined} />);
    for (const name of [
      "Open Review designer",
      "Open ChatGPT account",
      "Go to Home",
      "Install in Settings",
    ])
      expect(screen.queryByRole("button", { name })).not.toBeInTheDocument();
  });

  it("links the recommended parser to the Settings install card", () => {
    const onOpenPdfSettings = vi.fn();
    render(
      <HelpPage
        onClose={() => undefined}
        onOpenPdfSettings={onOpenPdfSettings}
      />,
    );

    fireEvent.click(
      screen.getByRole("button", { name: "Install in Settings" }),
    );
    expect(onOpenPdfSettings).toHaveBeenCalledTimes(1);
  });

  it("surfaces a shell failure for the privacy details link", async () => {
    openUrl.mockRejectedValueOnce(new Error("no browser is configured"));
    render(<HelpPage onClose={() => undefined} initialSection="privacy" />);

    await userEvent
      .setup()
      .click(screen.getByRole("link", { name: "Full privacy details" }));

    expect(openUrl).toHaveBeenCalledWith(
      "https://github.com/mdroste/pipeline/blob/main/PRIVACY.md",
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      /couldn.t open the link.*no browser is configured/i,
    );
  });

  it.each([
    ["github.com/mdroste/pipeline", "https://github.com/mdroste/pipeline"],
    [
      "User guides",
      "https://github.com/mdroste/pipeline/blob/main/docs/README.md",
    ],
  ])("surfaces a shell failure for the %s link", async (name, url) => {
    openUrl.mockRejectedValueOnce(new Error("no browser is configured"));
    render(<HelpPage onClose={() => undefined} />);

    await userEvent.setup().click(screen.getByRole("link", { name }));

    expect(openUrl).toHaveBeenCalledWith(url);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      /couldn.t open the link.*no browser is configured/i,
    );
  });

  it("links its footer to About Pipeline instead of repeating licenses", async () => {
    const navigate = vi.spyOn(router, "navigate").mockResolvedValue(true);
    try {
      render(<HelpPage onClose={() => undefined} />);
      expect(screen.queryByText(/MIT license/)).toBeNull();
      await userEvent.click(
        screen.getByRole("button", { name: "Version, updates, and licenses" }),
      );
      expect(navigate).toHaveBeenCalledWith({
        page: "settings",
        section: "pipeline",
      });
    } finally {
      navigate.mockRestore();
    }
  });
});
