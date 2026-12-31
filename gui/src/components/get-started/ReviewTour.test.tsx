import {
  fireEvent,
  render,
  screen,
  within,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import { useRef, useState } from "react";
import ExampleReview from "./ExampleReview";
import NavRail from "../NavRail";
import {
  ExampleReviewSurface,
  ExampleReviewSurfaceProvider,
  useExampleReviewSurface,
} from "./ExampleReviewSurface";
import { placeTutorialCoach } from "./useTutorialSpotlight";
import { EXAMPLE_ADAPTIVE_REVIEWERS } from "./exampleReviewData";
import TutorialCoach from "./TutorialCoach";
import { stageWord } from "../../lib/reviewRuns";
import { adaptiveAgentCountLabel } from "../../lib/autoReview";
import { SAMPLE_DESIGN_NAME } from "./reviewTutorialFixture";
import { REVIEW_TUTORIAL_STEPS, TUTORIAL_STEP } from "./reviewTutorialSteps";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
beforeEach(() => {
  invoke.mockReset();
  navigate.mockReset();
  localStorage.clear();
  Element.prototype.scrollIntoView = vi.fn();
});
const coach = () =>
  within(screen.getByRole("complementary", { name: "Example review" }));
// Clicks the coach's forward button and checks which step it reached.
async function advance(
  user: ReturnType<typeof userEvent.setup>,
  title: string,
  name = "Next",
) {
  await user.click(coach().getByRole("button", { name }));
  expect(coach().getByRole("heading", { name: title })).toBeVisible();
}
const navigate = vi.fn();
function TutorialRail({ collapsed = false }: { collapsed?: boolean }) {
  const surface = useExampleReviewSurface();
  return (
    <NavRail
      activePage={surface?.page ?? "home"}
      transientNavigation={!!surface?.page}
      dependenciesReady
      dependenciesLoading={false}
      width={216}
      collapsed={collapsed}
      onResize={() => {}}
      onNewRun={() => {}}
      onNavigate={navigate}
      onDependencies={() => {}}
    />
  );
}
function TutorialHost({ collapsed }: { collapsed: boolean }) {
  return (
    <ExampleReviewSurfaceProvider>
      <TutorialRail collapsed={collapsed} />
      <ExampleReviewSurface />
      <ExampleReview onClose={() => {}} />
    </ExampleReviewSurfaceProvider>
  );
}
/** Home's Review button, which starts the walkthrough's review. */
const HOME_REVIEW = /^Review a document Structured feedback on a draft$/;
async function setupToPreview(user: ReturnType<typeof userEvent.setup>) {
  await user.click(
    within(screen.getByTestId("example-review")).getByRole("button", {
      name: HOME_REVIEW,
    }),
  );
  await screen.findByRole("combobox", { name: "Workflow" });
  await advance(user, "The workflow");
  await advance(user, "Additional instructions");
  const note = screen.getByRole("textbox", { name: "Additional instructions" });
  await user.clear(note);
  await user.type(note, "Check the event-study assumptions.");
  await advance(user, "Models");
  // The model list has loaded once a model control names the example model.
  await screen.findAllByText(/^Example model/, {
    selector: "[data-model-column] span",
  });
  await advance(user, "Check before starting");
  await user.click(screen.getByRole("button", { name: "Details" }));
}

it.each([false, true])(
  "uses the production controls from New review to a cited page (sidebar minimized: %s)",
  async (collapsed) => {
    const user = userEvent.setup();
    const { rerender } = render(<TutorialHost collapsed={collapsed} />);
    expect(
      screen.queryByRole("navigation", { name: "Review walkthrough chapters" }),
    ).not.toBeInTheDocument();
    expect(
      coach().queryByRole("button", { name: /New review$/ }),
    ).not.toBeInTheDocument();
    await setupToPreview(user);
    const preview = screen.getByRole("region", { name: "Review details" });
    expect(
      within(preview).getByText("Check the event-study assumptions."),
    ).toBeVisible();
    // One model runs every step, so the table starts closed.
    const models = within(preview)
      .getByText("Models by step", {
        selector: ".ui-fold-title",
      })
      .closest("details")!;
    // The details a real Paper Review shows before it reads the paper.
    expect(preview).toHaveTextContent(SAMPLE_DESIGN_NAME);
    expect(preview).not.toHaveTextContent("auto-paper-review");
    expect(preview).toHaveTextContent(
      `Subject and method specialists${adaptiveAgentCountLabel(null)} for each document`,
    );
    expect(models).toHaveTextContent("Planning the review");
    expect(models).toHaveTextContent("Subject and method specialists");
    expect(models).toHaveTextContent("Validate reviewer feedback");
    expect(models).toHaveTextContent("Produce final review");
    expect(preview).not.toHaveTextContent(/adaptive agents/i);
    expect(models).not.toHaveTextContent(
      /check related comments|rank findings/i,
    );
    for (const [, label] of EXAMPLE_ADAPTIVE_REVIEWERS)
      expect(models).not.toHaveTextContent(label);
    await user.click(
      within(preview).getByRole("button", { name: "Start review" }),
    );
    expect(screen.getByTestId("review-run-content")).toBeVisible();
    // Preparation has chosen the specialists, so the paper summary shows.
    expect(screen.getByTestId("review-run-content")).toHaveTextContent(
      "Labor economics",
    );
    expect(
      screen.queryByRole("button", { name: /^Cancel .*\(/ }),
    ).not.toBeInTheDocument();
    const runningText = screen.getByTestId("review-run-content").textContent;
    expect(
      coach().queryByRole("button", { name: "Go to Home" }),
    ).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Home" }).closest("[inert]"),
    ).toBeNull();
    expect(
      screen.getByRole("button", { name: "Settings" }).closest("[inert]"),
    ).not.toBeNull();
    // Replacing the row with its icon (or vice versa) keeps the new target live.
    rerender(<TutorialHost collapsed={!collapsed} />);
    const home = screen.getByRole("button", { name: "Home" });
    await waitFor(() => expect(home.closest("[inert]")).toBeNull());
    // Tab wraps from the coach to the external target; Shift+Tab wraps back.
    const last = coach().getByRole("button", { name: "Skip to results" });
    last.focus();
    await user.tab();
    expect(home).toHaveFocus();
    await user.tab({ shift: true });
    expect(last).toHaveFocus();
    if (collapsed) {
      home.focus();
      await user.keyboard("{Enter}");
    } else {
      await user.click(home);
    }
    expect(navigate).not.toHaveBeenCalled();
    expect(screen.queryByTestId("review-run-content")).not.toBeInTheDocument();
    expect(
      screen.getByRole("heading", { name: "What would you like to do?" }),
    ).toBeVisible();
    // Home lists it as it lists any running review, by its current stage.
    const resume = screen.getByRole("button", {
      name: `port-harlan-brt.pdf ${stageWord("dispatching")} Running`,
    });
    expect(resume.closest("[inert]")).toBeNull();
    expect(
      within(screen.getByTestId("example-review"))
        .getByRole("button", { name: HOME_REVIEW })
        .closest("[inert]"),
    ).not.toBeNull();
    await user.click(resume);
    expect(
      screen.getByRole("button", { name: "Home" }).closest("[inert]"),
    ).not.toBeNull();
    expect(screen.getByTestId("review-run-content").textContent).toBe(
      runningText,
    );
    // Back can revisit the detour and resume the same sample again.
    await user.click(coach().getByRole("button", { name: "Back" }));
    await user.click(
      screen.getByRole("button", { name: /^port-harlan-brt\.pdf/ }),
    );
    await advance(user, "Checking and ranking", "Skip ahead");
    const stages = screen.getByRole("complementary", { name: "Review steps" });
    expect(stages).toHaveTextContent("Independent reviewers");
    for (const [, label] of EXAMPLE_ADAPTIVE_REVIEWERS)
      expect(stages).toHaveTextContent(label);
    expect(stages).toHaveTextContent("Validate reviewer feedback");
    expect(stages).toHaveTextContent("Produce final review");
    // As in a real review, the report opens when the run finishes.
    await advance(user, "The report", "Finish the run");
    await screen.findByRole("navigation", {
      name: "Revision priorities",
    });
    // Like a real report, it opens with the findings, not a list of reviewers.
    const report = screen.getByRole("tabpanel");
    expect(report).not.toHaveTextContent("Review team");
    expect(report).not.toHaveTextContent(/core reviewers/i);
    await user.click(screen.getByRole("tab", { name: /Findings/ }));
    const issue = await screen.findByRole("button", {
      name: (name) => name.startsWith("The $2.30 return does not follow"),
      expanded: false,
    });
    await user.click(issue);
    // Returning to an already expanded finding must keep its evidence reachable.
    await user.click(coach().getByRole("button", { name: "Back" }));
    await user.click(screen.getByRole("tab", { name: /Findings/ }));
    await user.click(
      screen.getByRole("button", { name: "View Page 6 evidence" }),
    );
    expect(screen.getByRole("tab", { name: "Sources" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    await screen.findByRole("heading", { name: "Page 6" }, { timeout: 5000 });
    await advance(user, "Try it with your own paper", "Explore on your own");
    expect(screen.getByText(/^Example complete\./)).toBeInTheDocument();
    await user.click(screen.getByRole("tab", { name: /Findings/ }));
    expect(
      screen.getByRole("button", {
        name: /Export all \d+ findings with notes/,
      }),
    ).toBeDisabled();
    expect(
      screen.getByRole("button", { name: "Export (example only)" }),
    ).toBeDisabled();
    expect(invoke).not.toHaveBeenCalled();
  },
);

it("walks a wide report from the first finding to the page beside it", async () => {
  const user = userEvent.setup();
  // A wide report lists the findings beside the selected one, which is
  // already shown, and opens a cited page beside the finding.
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue(
    new DOMRect(0, 0, 1200, 800),
  );
  render(<ExampleReview onClose={() => {}} />);
  await user.click(coach().getByRole("button", { name: "Skip to results" }));
  await user.click(screen.getByRole("tab", { name: /Findings/ }));
  expect(
    coach().getByRole("heading", { name: "Open a finding" }),
  ).toBeVisible();
  const detail = await screen.findByRole("region", { name: "Finding 1" });
  const row = document.querySelector<HTMLElement>(
    REVIEW_TUTORIAL_STEPS[TUTORIAL_STEP.finding].target,
  );
  expect(row).not.toBeNull();
  // The spotlight isolates the row once the panel has drawn.
  await waitFor(() => {
    expect(row!.closest("[inert]")).toBeNull();
    expect(detail.closest("[inert]")).not.toBeNull();
  });
  await user.click(
    within(row!).getByRole("button", {
      name: (name) => name.startsWith("The $2.30 return does not follow"),
    }),
  );
  expect(
    coach().getByRole("heading", { name: "Check the evidence" }),
  ).toBeVisible();
  await user.click(
    within(detail).getByRole("button", { name: "View Page 6 evidence" }),
  );
  expect(coach().getByRole("heading", { name: "Sources" })).toBeVisible();
  const pane = screen.getByRole("complementary", {
    name: "Source for finding 1",
  });
  expect(
    document.querySelector(REVIEW_TUTORIAL_STEPS[TUTORIAL_STEP.sources].target),
  ).toBe(pane);
  // Going back keeps the finding step: the row is still the way forward.
  await user.click(coach().getByRole("button", { name: "Back" }));
  await user.click(coach().getByRole("button", { name: "Back" }));
  await user.click(screen.getByRole("tab", { name: /Findings/ }));
  expect(
    coach().getByRole("heading", { name: "Open a finding" }),
  ).toBeVisible();
  vi.restoreAllMocks();
});

it("keeps off-target actions inert, supports Back, and resets the sample on replay", async () => {
  const user = userEvent.setup();
  const bounds = vi
    .spyOn(HTMLElement.prototype, "getBoundingClientRect")
    .mockImplementation(function (this: HTMLElement) {
      if (this.dataset.reviewTour === "run-preview")
        return new DOMRect(120, 60, 780, 650);
      if (this.dataset.reviewTour === "start-review")
        return new DOMRect(740, 645, 140, 40);
      if (this.classList.contains("review-tutorial-coach"))
        return new DOMRect(0, 0, 360, 300);
      return new DOMRect();
    });
  render(<ExampleReview onClose={() => {}} />);
  const other = screen.getByRole("button", { name: /^Open a project / });
  expect(other.closest("[inert]")).not.toBeNull();
  await setupToPreview(user);
  await waitFor(() =>
    expect(
      screen.getByRole("complementary", { name: "Example review" }),
    ).toHaveStyle({ left: "16px" }),
  );
  bounds.mockRestore();
  await user.click(coach().getByRole("button", { name: "Back" }));
  expect(
    screen.queryByRole("region", { name: "Review details" }),
  ).not.toBeInTheDocument();
  await user.click(coach().getByRole("button", { name: "Restart" }));
  expect(screen.getByRole("button", { name: HOME_REVIEW })).toBeVisible();
  await user.click(screen.getByRole("button", { name: HOME_REVIEW }));
  expect(
    screen.getByRole("textbox", { name: "Additional instructions" }),
  ).not.toHaveValue("Check the event-study assumptions.");
  expect(invoke).not.toHaveBeenCalled();
});

it("restores the user’s mounted page, draft, and focus when the tutorial exits", async () => {
  const user = userEvent.setup();
  function Host() {
    const [open, setOpen] = useState(false);
    return (
      <ExampleReviewSurfaceProvider>
        <TutorialRail />
        <ExampleReviewSurface>
          <button onClick={() => setOpen(true)}>Open walkthrough</button>
          <input
            aria-label="Existing draft"
            defaultValue="My unfinished review"
          />
        </ExampleReviewSurface>
        {open && (
          <ExampleReview
            onClose={() => setOpen(false)}
            backLabel="Back to setup"
          />
        )}
      </ExampleReviewSurfaceProvider>
    );
  }
  render(<Host />);
  const opener = screen.getByRole("button", { name: "Open walkthrough" });
  const draft = screen.getByRole("textbox", { name: "Existing draft" });
  await user.click(opener);
  expect(draft).not.toBeVisible();
  await setupToPreview(user);
  await user.click(
    within(screen.getByRole("region", { name: "Review details" })).getByRole(
      "button",
      { name: "Start review" },
    ),
  );
  await user.click(screen.getByRole("button", { name: "Home" }));
  await user.keyboard("{Escape}");
  await waitFor(() => expect(opener).toHaveFocus());
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(screen.getByRole("textbox", { name: "Existing draft" })).toBe(draft);
  expect(draft).toHaveValue("My unfinished review");
  expect(draft.closest("[inert]")).toBeNull();
  await user.click(screen.getByRole("button", { name: "Home" }));
  expect(navigate).toHaveBeenCalledWith("home");
});

it("blocks live-app shortcuts while keeping editing shortcuts available", async () => {
  const user = userEvent.setup();
  const liveShortcut = vi.fn();
  window.addEventListener("keydown", liveShortcut);
  const { unmount } = render(<ExampleReview onClose={() => {}} />);
  fireEvent.keyDown(document, { key: "n", ctrlKey: true });
  expect(liveShortcut).not.toHaveBeenCalled();
  await user.click(screen.getByRole("button", { name: HOME_REVIEW }));
  await advance(user, "The workflow");
  await advance(user, "Additional instructions");
  liveShortcut.mockClear();
  const note = screen.getByRole("textbox", { name: "Additional instructions" });
  expect(fireEvent.keyDown(note, { key: "a", ctrlKey: true })).toBe(true);
  expect(liveShortcut).toHaveBeenCalledOnce();
  unmount();
  liveShortcut.mockClear();
  fireEvent.keyDown(document, { key: "n", ctrlKey: true });
  expect(liveShortcut).toHaveBeenCalledOnce();
  window.removeEventListener("keydown", liveShortcut);
});

it("keeps the coach away from a bottom-right target and inside a narrow viewport", () => {
  const position = placeTutorialCoach(
    { left: 950, top: 650, width: 180, height: 50 },
    360,
    280,
    1200,
    800,
  );
  expect(position).toEqual({ left: 16, top: 504 });
  const narrow = placeTutorialCoach(
    { left: 16, top: 30, width: 300, height: 100 },
    328,
    250,
    360,
    700,
  );
  expect(narrow.left).toBeGreaterThanOrEqual(16);
  expect(narrow.left + 328).toBeLessThanOrEqual(344);
  expect(narrow.top).toBeGreaterThanOrEqual(130);
});

it("keeps the source explanation in the bottom right when its spotlight fills the content area", async () => {
  let panelTop = 100;
  const bounds = vi
    .spyOn(HTMLElement.prototype, "getBoundingClientRect")
    .mockImplementation(function (this: HTMLElement) {
      if (this.getAttribute("role") === "tabpanel")
        return new DOMRect(
          240,
          panelTop,
          window.innerWidth - 240,
          window.innerHeight,
        );
      if (this.classList.contains("review-tutorial-coach"))
        return new DOMRect(0, 0, 360, 280);
      return new DOMRect();
    });
  function SourceStep() {
    const root = useRef<HTMLDivElement>(null);
    const noop = () => {};
    return (
      <div ref={root}>
        <div role="tabpanel" id="report-panel-sources">
          Source document
        </div>
        <TutorialCoach
          root={root}
          steps={[REVIEW_TUTORIAL_STEPS[TUTORIAL_STEP.sources]]}
          step={0}
          label="Example review"
          icon="review"
          completionTitle="Complete"
          onNext={noop}
          onBack={noop}
          onRestart={noop}
          onSkip={noop}
          onExplore={noop}
          onClose={noop}
        />
      </div>
    );
  }
  try {
    const { container } = render(<SourceStep />);
    const guide = screen.getByRole("complementary", {
      name: "Example review",
    });
    const bottomRight = {
      left: `${window.innerWidth - 360 - 16}px`,
      top: `${window.innerHeight - 280 - 16}px`,
    };
    expect(guide).toHaveStyle(bottomRight);
    expect(container.querySelector(".review-tutorial-spotlight")).toHaveStyle({
      top: "94px",
    });
    panelTop = 20;
    fireEvent.scroll(screen.getByRole("tabpanel"));
    await waitFor(() =>
      expect(container.querySelector(".review-tutorial-spotlight")).toHaveStyle(
        { top: "14px" },
      ),
    );
    expect(guide).toHaveStyle(bottomRight);
  } finally {
    bounds.mockRestore();
  }
});
