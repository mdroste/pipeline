import { describe, it, expect } from "vitest";
import { render, screen, within } from "@testing-library/react";
import ReviewRoutingCard from "./ReviewRoutingCard";

describe("ReviewRoutingCard", () => {
  it("shows the auto-detected subject and selected specialists", () => {
    render(
      <ReviewRoutingCard
        routing={{
          primaryDomain: "Economics",
          subject: "Quantitative macroeconomics",
          subjectIds: ["subject_economics_macro"],
          subjectLabels: ["Economics — Macroeconomics"],
          methodIds: ["formal_proofs"],
          methodLabels: ["Method — Formal Proofs"],
          specialistIds: ["subject_economics_macro", "formal_proofs"],
          specialistLabels: [
            "Economics — Macroeconomics",
            "Method — Formal Proofs",
          ],
        }}
      />,
    );
    const card = screen.getByRole("region", { name: "About this paper" });
    expect(within(card).getByText("Economics")).toBeInTheDocument();
    expect(
      within(card).getByText("Quantitative macroeconomics"),
    ).toBeInTheDocument();
    // Chips drop the prefix their row already states; the title keeps it.
    const subjects = within(card).getByText("Subjects").nextElementSibling!;
    expect(
      within(subjects as HTMLElement).getByRole("listitem"),
    ).toHaveTextContent(/^Macroeconomics$/);
    expect(
      within(subjects as HTMLElement).getByText("Macroeconomics"),
    ).toHaveAttribute("title", "Economics — Macroeconomics");
    const methods = within(card).getByText("Methods").nextElementSibling!;
    expect(
      within(methods as HTMLElement).getByRole("listitem"),
    ).toHaveTextContent(/^Formal Proofs$/);
  });

  it("keeps the discipline on a subject chip from outside the paper's domain", () => {
    render(
      <ReviewRoutingCard
        routing={{
          primaryDomain: "economics",
          subject: "Wage setting",
          subjectLabels: [
            "Economics — Labor Macroeconomics",
            "Statistics — Causal Inference",
          ],
          methodLabels: [],
          specialistIds: [],
          specialistLabels: [],
        }}
      />,
    );
    const items = within(
      screen.getByText("Subjects").nextElementSibling as HTMLElement,
    ).getAllByRole("listitem");
    expect(items.map((item) => item.textContent)).toEqual([
      "Labor Macroeconomics",
      "Statistics — Causal Inference",
    ]);
    // An empty Methods group is left out rather than shown blank.
    expect(screen.queryByText("Methods")).not.toBeInTheDocument();
  });

  it("lists the combined specialists when the backend sends no groups", () => {
    render(
      <ReviewRoutingCard
        routing={{
          primaryDomain: "Economics",
          subject: "Monetary economics",
          specialistIds: ["subject_economics_monetary"],
          specialistLabels: ["Economics — Monetary"],
        }}
      />,
    );
    const card = screen.getByRole("region", { name: "About this paper" });
    expect(within(card).getByText("Specialists")).toBeInTheDocument();
    expect(within(card).getByRole("listitem")).toHaveTextContent(/^Monetary$/);
  });
});
