import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import HelpPage from "./HelpPage";
import { TOPICS } from "./help/topics";
import { version as appVersion } from "../../package.json";
import { onGetStartedRequest } from "../lib/getStarted";
import { HELP_SECTIONS, router } from "../lib/router";
import {
  FLAPPY_HIGH_SCORE_KEY,
  persistFlappyHighScore,
  readFlappyHighScore,
} from "../lib/flappyScore";

const getVersion = vi.hoisted(() => vi.fn());
const openUrl = vi.hoisted(() => vi.fn());

vi.mock("@tauri-apps/api/app", () => ({ getVersion }));
vi.mock("@tauri-apps/plugin-shell", () => ({ open: openUrl }));

const topics = () => screen.getByRole("navigation", { name: "Help topics" });
const topic = (name: string) => within(topics()).getByRole("button", { name });

describe("HelpPage", () => {
  beforeEach(() => {
    localStorage.clear();
    getVersion.mockReset();
    getVersion.mockResolvedValue(appVersion);
    openUrl.mockReset();
  });

  it("shows the current application version", async () => {
    render(<HelpPage />);
    expect(
      await screen.findByText(`Pipeline ${appVersion}`),
    ).toBeInTheDocument();
  });

  it("titles the page with the open topic", () => {
    render(<HelpPage />);
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(
      /^Getting started$/,
    );
    expect(
      screen.getByRole("heading", { level: 2, name: "Help" }),
    ).toBeVisible();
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
    render(<HelpPage />);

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

  it("lists every topic and shows one at a time", async () => {
    render(<HelpPage />);
    expect(
      within(topics())
        .getAllByRole("button")
        .map((button) => button.textContent),
    ).toEqual([
      "Getting started",
      "Reviews",
      "Workflows",
      "PDF extraction",
      "Projects",
      "Conversations",
      "Automations",
      "Keyboard shortcuts",
      "Storage and backup",
      "Data and privacy",
      "Troubleshooting",
    ]);
    expect(topic("Getting started")).toHaveAttribute("aria-current", "page");
    expect(
      screen.queryByRole("heading", { name: "Start a review" }),
    ).not.toBeInTheDocument();

    await userEvent.click(topic("Reviews"));

    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(
      /^Reviews$/,
    );
    expect(topic("Reviews")).toHaveAttribute("aria-current", "page");
    expect(topic("Getting started")).not.toHaveAttribute("aria-current");
    // Starting a review and reading its report are one topic.
    for (const name of [
      "Start a review",
      "Read the report",
      "Share and compare",
    ])
      expect(screen.getByRole("heading", { level: 2, name })).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "Set up Pipeline" }),
    ).not.toBeInTheDocument();
  });

  it("has a topic for every Help route", () => {
    expect(TOPICS.map(({ id }) => id)).toEqual([...HELP_SECTIONS]);
  });

  it("lists the built-in workflows by what they do", () => {
    render(<HelpPage initialSection="workflows" />);

    for (const name of [
      "Paper Review",
      "Slide Review",
      "Grant Proposal Review",
      "Deslopify",
      "Pangram Check",
    ])
      expect(screen.getByText(name, { selector: "dt" })).toBeVisible();
    expect(
      screen.getByText(/Finds the paragraphs that read as AI/i),
    ).toBeVisible();
    // What Deslopify's verdicts mean, and what they can't show.
    expect(
      screen.getByText(/It can’t show who wrote a passage/i),
    ).toHaveTextContent("Reads as AI or No clear signs");
    // Researchers see "workflow"; "review design" is the older name.
    expect(screen.queryByText(/review design/i)).not.toBeInTheDocument();
  });

  it("lists each report tab, project section, and automation timing", () => {
    render(<HelpPage />);

    expect(
      screen.getByText(/The models, usage, and quality checks/i),
    ).toBeInTheDocument();
    expect(
      screen.getByText(/Search findings, check evidence, and add notes/i),
    ).toBeInTheDocument();
    expect(
      screen.getByText("Edits the assistant proposed, and version control"),
    ).toBeInTheDocument();
    for (const timing of [
      "Now",
      "Later",
      "At an interval",
      "On a schedule",
      "When something happens",
    ])
      expect(screen.getByText(timing)).toBeInTheDocument();
  });

  it("says what each kind of work sends to a provider", () => {
    render(<HelpPage initialSection="privacy" />);

    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(
      "Data and privacy",
    );
    expect(topic("Data and privacy")).toHaveAttribute("aria-current", "page");
    expect(screen.getByText(/any material you add/i)).toBeVisible();
    expect(
      screen.getByText(/sends its prompt and the material it can read/i),
    ).toBeVisible();
    expect(screen.getByText(/plan and data-use terms/i)).toBeVisible();
  });

  it("moves focus to the title when a topic links to another", async () => {
    render(<HelpPage initialSection="reviews" />);
    const link = screen
      .getAllByRole("button", { name: "Workflows" })
      .find((button) => !topics().contains(button))!;

    await userEvent.click(link);

    const title = screen.getByRole("heading", { level: 1 });
    expect(title).toHaveTextContent("Workflows");
    await waitFor(() => expect(title).toHaveFocus());
  });

  it("opens the topic a shortcut asks for while Help is open", async () => {
    render(<HelpPage />);
    await act(() =>
      router.navigate({ page: "help", section: "shortcuts" }).then(() => {}),
    );
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(
      "Keyboard shortcuts",
    );
    await act(() => router.navigate({ page: "home" }).then(() => {}));
  });

  it("searches every topic, and clearing returns to the open one", async () => {
    const user = userEvent.setup();
    render(<HelpPage initialSection="reviews" />);
    const search = screen.getByRole("searchbox", { name: "Search Help" });
    const listed = () =>
      within(topics())
        .getAllByRole("button")
        .map((button) => button.textContent);

    await user.type(search, "backup");
    expect(listed()).toEqual(["Storage and backup"]);
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(
      "Storage and backup",
    );
    expect(screen.getByRole("status")).toHaveTextContent("1 topic found.");

    // A topic named by the search comes before ones that only mention it.
    await user.clear(search);
    await user.type(search, "automations");
    expect(listed().length).toBeGreaterThan(1);
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(
      "Automations",
    );

    await user.keyboard("{Escape}");
    expect(search).toHaveValue("");
    expect(listed()).toHaveLength(11);
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(
      "Reviews",
    );
  });

  it("says so when nothing matches", async () => {
    render(<HelpPage />);
    await userEvent.type(
      screen.getByRole("searchbox", { name: "Search Help" }),
      "zebrafish",
    );
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(
      "No matches for “zebrafish”",
    );
    expect(within(topics()).queryAllByRole("button")).toHaveLength(0);
  });

  it("starts the setup guide and the sample walkthroughs", async () => {
    const user = userEvent.setup();
    const opened = vi.fn();
    const stop = onGetStartedRequest(opened);
    render(<HelpPage />);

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

  it("links places in the text to the pages they name", async () => {
    const onNavigate = vi.fn();
    render(<HelpPage onNavigate={onNavigate} />);

    for (const [page, name] of [
      ["Reviews", "New › New review"],
      ["Reviews", "Reviews › Review history"],
      ["Workflows", "Workflow gallery"],
      ["Workflows", "Workflow designer"],
      ["Projects", "Projects › All projects"],
    ]) {
      fireEvent.click(topic(page));
      fireEvent.click(screen.getByRole("button", { name }));
    }

    expect(onNavigate.mock.calls.map((call) => call[0])).toEqual([
      "main",
      "history",
      "gallery",
      "pipeline",
      "project-index",
    ]);
  });

  it("opens the matching Settings card for each connection", () => {
    const navigate = vi.spyOn(router, "navigate").mockResolvedValue(true);
    render(<HelpPage onNavigate={vi.fn()} />);

    for (const name of [
      "ChatGPT plan",
      "Claude plan",
      "API key",
      "Local server",
    ])
      fireEvent.click(screen.getByRole("button", { name }));

    expect(
      navigate.mock.calls.map(([route]) =>
        route.page === "settings" ? [route.section, route.targetId] : route,
      ),
    ).toEqual([
      ["providers", "workspace-provider"],
      ["providers", "anthropic-provider"],
      ["providers", "openai-provider"],
      ["providers", "local-provider"],
    ]);
    navigate.mockRestore();
  });

  it("names places without linking them when no navigator is provided", () => {
    render(<HelpPage />);
    for (const name of ["Settings › Models", "ChatGPT plan", "Full Parser"])
      expect(screen.queryByRole("button", { name })).not.toBeInTheDocument();
    expect(screen.getByText("ChatGPT plan")).toBeVisible();
  });

  it("links the Full Parser to its install card in Settings", () => {
    const onOpenPdfSettings = vi.fn();
    render(<HelpPage onOpenPdfSettings={onOpenPdfSettings} />);

    fireEvent.click(screen.getByRole("button", { name: "Full Parser" }));
    expect(onOpenPdfSettings).toHaveBeenCalledTimes(1);
  });

  it("surfaces a shell failure for the privacy details link", async () => {
    openUrl.mockRejectedValueOnce(new Error("no browser is configured"));
    render(<HelpPage initialSection="privacy" />);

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

  it("surfaces a shell failure for the user guides link", async () => {
    openUrl.mockRejectedValueOnce(new Error("no browser is configured"));
    render(<HelpPage />);

    await userEvent.click(screen.getByRole("link", { name: "User guides" }));

    expect(openUrl).toHaveBeenCalledWith(
      "https://github.com/mdroste/pipeline/blob/main/docs/README.md",
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      /couldn.t open the link.*no browser is configured/i,
    );
  });

  it("links the version to About Pipeline", async () => {
    const navigate = vi.spyOn(router, "navigate").mockResolvedValue(true);
    try {
      render(<HelpPage />);
      await userEvent.click(
        await screen.findByRole("button", { name: `Pipeline ${appVersion}` }),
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
