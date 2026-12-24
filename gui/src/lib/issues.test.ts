import { describe, it, expect } from "vitest";
import findingsV2 from "../../tests/fixtures/workflow/findings-v2.json";
import {
  doiUrl,
  parseIssues,
  severityRank,
  detectReportIssues,
  renderSpecialistMarkdown,
  renderStructuredMarkdown,
} from "./issues";
import type { PipelineReport } from "./reviewTypes";

describe("issues parsing", () => {
  it("reads findings from plain, fenced, and prose forms", () => {
    const json = JSON.stringify({ issues: [{ title: "A finding" }] });
    for (const text of [
      json,
      "```json\n" + json + "\n```",
      "The answer is " + json + " above.",
    ]) {
      expect(parseIssues(text)?.[0].title).toBe("A finding");
    }
    expect(parseIssues("no json here")).toBeNull();
  });

  it("skips malformed candidates and preserves brackets inside strings", () => {
    const json = JSON.stringify({
      issues: [{ title: "A finding", body: "} ]" }],
    });
    expect(parseIssues("bad [x] then " + json)?.[0].body).toBe("} ]");
    expect(
      parseIssues("```json\n{bad}\n```\n```json\n" + json + "\n```")?.[0].title,
    ).toBe("A finding");
  });

  it("parses an { issues: [...] } object", () => {
    const text = JSON.stringify({
      issues: [
        {
          id: "1",
          title: "Identification is weak",
          severity: "High",
          section: "4",
          body: "The IV...",
        },
        { id: "2", title: "Typo in Table 2", severity: "low", body: "Minor." },
      ],
    });
    const issues = parseIssues(text)!;
    expect(issues).toHaveLength(2);
    expect(issues[0].severity).toBe("high"); // normalized lowercase
    expect(issues[0].section).toBe("4");
    expect(issues[1].id).toBe("2");
  });

  it("parses a bare array and fills missing ids", () => {
    const issues = parseIssues('[{"title":"A"},{"title":"B"}]')!;
    expect(issues.map((i) => i.id)).toEqual(["1", "2"]);
  });

  it("parses the canonical findings envelope", () => {
    const issues = parseIssues(
      JSON.stringify({
        findings: [
          {
            id: "support-condition",
            title: "Support condition is missing",
            priority: "major",
            category: "Correctness",
            body: "Details",
          },
        ],
      }),
    )!;
    expect(issues[0]).toMatchObject({
      id: "support-condition",
      severity: "high",
      section: "Correctness",
    });
  });

  it("normalizes bounded evidence links and drops unsafe artifact paths", () => {
    const issues = parseIssues(
      JSON.stringify({
        issues: [
          {
            title: "Evidence-backed issue",
            evidence: [
              {
                page: 4,
                node_id: "node-12",
                description: "Proposition statement",
              },
              {
                artifact_path: "artifacts/figures/figure-2.png",
                asset_id: "figure-2",
              },
              { artifact_path: "../outside.txt", page: -1 },
            ],
          },
        ],
      }),
    )!;
    expect(issues[0].evidence).toEqual([
      { page: 4, nodeId: "node-12", description: "Proposition statement" },
      { assetId: "figure-2", artifactPath: "artifacts/figures/figure-2.png" },
    ]);
  });

  it("keeps only host evidence verification statuses", () => {
    const issues = parseIssues(
      JSON.stringify({
        issues: [
          {
            title: "Checked issue",
            evidence: [
              { page: 2, quote: "a", verification_status: "verified" },
              { page: 3, quote: "b", verification_status: "not_found" },
              { page: 4, quote: "c", verification_status: "trust me" },
              { page: 5, quote: "d", verification_status: "unverified" },
            ],
          },
        ],
      }),
    )!;
    expect(issues[0].evidence?.map((item) => item.verificationStatus)).toEqual([
      "verified",
      "not_found",
      undefined,
      undefined,
    ]);
  });

  it("continues past valid non-issue JSON to a later issue candidate", () => {
    const issues = parseIssues(
      'metadata: {"model":"x"}\nresult: {"issues":[{"title":"Actual issue","severity":"major"}]}',
    )!;
    expect(issues).toHaveLength(1);
    expect(issues[0]).toMatchObject({
      title: "Actual issue",
      severity: "high",
    });
  });

  it("handles a large unmatched-brace prefix in linear time and recovers later JSON", () => {
    const text =
      "{".repeat(30_000) +
      JSON.stringify({ issues: [{ title: "Recovered issue" }] });
    expect(parseIssues(text)?.[0].title).toBe("Recovered issue");
  });

  it("bounds nesting state for a hostile near-limit unmatched prefix", () => {
    const text =
      "{".repeat(900_000) +
      JSON.stringify({
        issues: [{ title: "Recovered after hostile nesting" }],
      });
    expect(parseIssues(text)?.[0].title).toBe(
      "Recovered after hostile nesting",
    );
  });

  it("rejects issue arrays above the rendering safety cap", () => {
    const text = JSON.stringify({
      issues: Array.from({ length: 1_001 }, (_, i) => ({
        title: `Issue ${i}`,
      })),
    });
    expect(parseIssues(text)).toBeNull();
  });

  it("canonicalizes severity aliases and makes duplicate ids unique", () => {
    const issues = parseIssues(
      JSON.stringify({
        issues: [
          { id: "same", title: "A", severity: "critical" },
          { id: "same", title: "B", severity: "moderate" },
          { id: "same", title: "C", severity: "suggestion" },
        ],
      }),
    )!;
    expect(issues.map((issue) => issue.id)).toEqual([
      "same",
      "same#2",
      "same#3",
    ]);
    expect(issues.map((issue) => issue.severity)).toEqual([
      "high",
      "medium",
      "low",
    ]);
  });

  it("rejects non-issue JSON", () => {
    expect(parseIssues('{"metadata":{"title":"x"}}')).toBeNull();
    expect(parseIssues("prose, not json")).toBeNull();
    expect(parseIssues("[1,2,3]")).toBeNull(); // array of non-objects
  });

  it("orders severities via severityRank", () => {
    expect(severityRank("high")).toBeLessThan(severityRank("medium"));
    expect(severityRank("medium")).toBeLessThan(severityRank("low"));
    expect(severityRank("low")).toBeLessThan(severityRank("unknown"));
  });

  it("detectReportIssues picks the last issues-shaped step", () => {
    const report = {
      step_outputs: [
        {
          step_id: "a",
          step_label: "A",
          phase: "parallel",
          agent: "",
          raw_text: "prose",
        },
        {
          step_id: "s",
          step_label: "Synth",
          phase: "sequential",
          agent: "",
          raw_text: '{"issues":[{"title":"X"}]}',
        },
      ],
      report_date: "2026-01-01",
      paper_hash: "h",
      orientation: {},
    } as unknown as PipelineReport;
    const issues = detectReportIssues(report)!;
    expect(issues).toHaveLength(1);
    expect(issues[0].title).toBe("X");
  });

  describe("a real findings-v2 product", () => {
    const report = {
      products: {
        schema_version: 1,
        primary_step_id: "synthesis",
        findings: findingsV2.published,
      },
      step_outputs: findingsV2.step_outputs,
    } as unknown as PipelineReport;

    it("attributes a finding through reviewer_ids", () => {
      expect(findingsV2.published.findings[0]).not.toHaveProperty("sources");
      expect(detectReportIssues(report)?.[0].sources).toEqual([
        "Technical review",
        "Identification review",
      ]);
    });

    it("keeps outside-source locators and the cited line", () => {
      const [web, paper, source] = detectReportIssues(report)![0].evidence!;
      expect(web).toMatchObject({
        url: "https://example.org/series/gdp",
        publisher: "Example Statistics Office",
        accessedAt: "2026-10-30",
      });
      expect(paper.doi).toBe("10.1000/xyz123");
      expect(source).toMatchObject({
        artifactPath: "context/source-evidence/analysis/main.do",
        lineStart: 120,
        lineEnd: 135,
      });
    });
  });

  it("keeps a bare URL as evidence", () => {
    const issues = parseIssues(
      JSON.stringify({
        issues: [{ title: "X", evidence: [{ url: "https://example.org/a" }] }],
      }),
    );
    expect(issues?.[0].evidence).toEqual([
      expect.objectContaining({ url: "https://example.org/a" }),
    ]);
  });

  it.each([
    ["10.1000/xyz123", "https://doi.org/10.1000/xyz123"],
    ["doi:10.1000/xyz123", "https://doi.org/10.1000/xyz123"],
    ["https://doi.org/10.1000/xyz123", "https://doi.org/10.1000/xyz123"],
    ["10.1007/s1\\_2", "https://doi.org/10.1007/s1_2"],
    ["http://dx.doi.org/10.1000/a b", "https://doi.org/10.1000/a%20b"],
  ])("links the DOI %s", (doi, url) => {
    expect(doiUrl(doi)).toBe(url);
  });

  it("uses the canonical published findings product", () => {
    const report = {
      products: {
        schema_version: 1,
        primary_step_id: "validate",
        findings: {
          schema_version: 1,
          source_step_id: "validate",
          source_step_label: "Validate",
          findings: [
            {
              id: "missing-support",
              title: "Support condition is missing",
              category: "Correctness",
              priority: "major",
              body: "The proposition needs an additional restriction.",
              sources: ["technical", "econometrics"],
              evidence: [{ source_path: "chapters/model.tex", line_start: 42 }],
            },
          ],
        },
      },
      step_outputs: [
        {
          step_id: "legacy",
          step_label: "Legacy",
          phase: "sequential",
          agent: "",
          raw_text: '{"issues":[{"title":"Wrong fallback"}]}',
        },
      ],
    } as unknown as PipelineReport;

    expect(detectReportIssues(report)).toEqual([
      {
        id: "missing-support",
        title: "Support condition is missing",
        severity: "high",
        section: "Correctness",
        body: "The proposition needs an additional restriction.",
        sources: ["technical", "econometrics"],
        evidence: [{ sourcePath: "chapters/model.tex", lineStart: 42 }],
      },
    ]);
  });

  it("names reviewers by their step labels", () => {
    const report = {
      products: {
        schema_version: 1,
        primary_step_id: "validate",
        findings: {
          schema_version: 1,
          source_step_id: "validate",
          source_step_label: "Validate",
          findings: [
            {
              id: "one",
              title: "One",
              body: "Body",
              sources: ["causal_identification", "retired_step"],
            },
          ],
        },
      },
      step_outputs: [
        {
          step_id: "causal_identification",
          step_label: "Method — Causal Identification",
          phase: "parallel",
          agent: "",
          raw_text: "",
        },
      ],
    } as unknown as PipelineReport;

    expect(detectReportIssues(report)?.[0].sources).toEqual([
      "Method — Causal Identification",
      "retired_step",
    ]);
  });

  it("does not infer a different product when a current report publishes no findings", () => {
    const report = {
      products: {
        schema_version: 1,
        primary_step_id: "validate",
        findings: {
          schema_version: 1,
          source_step_id: "validate",
          source_step_label: "Validate",
          findings: [],
        },
      },
      step_outputs: [
        {
          step_id: "legacy",
          step_label: "Legacy",
          phase: "sequential",
          agent: "",
          raw_text: '{"issues":[{"title":"Wrong fallback"}]}',
        },
      ],
    } as unknown as PipelineReport;

    expect(detectReportIssues(report)).toEqual([]);
  });
});

describe("renderSpecialistMarkdown", () => {
  it("renders specialist findings back to the referee format", () => {
    const text = JSON.stringify({
      findings: [
        {
          title: "Sign error",
          in_the_paper: "Claim",
          problem: "Analysis",
          consequence: "Effect",
          what_would_help: "Fix",
          evidence: [{ page: 12, quote: "the sign flips" }],
        },
      ],
    });
    const markdown = renderSpecialistMarkdown(text);
    expect(markdown).toContain("**#1. Sign error**");
    expect(markdown).toContain("- **The problem:** Analysis");
    expect(markdown).toContain("p. 12 · “the sign flips”");
  });

  it("keeps the URL and DOI of an external source", () => {
    const markdown = renderSpecialistMarkdown(
      JSON.stringify({
        findings: [
          {
            title: "Prior result",
            problem: "Analysis",
            what_would_help: "Fix",
            evidence: [
              {
                description: "Prior paper",
                url: "https://example.org/paper",
                doi: "doi:10.1000/xyz",
              },
            ],
          },
        ],
      }),
    );
    expect(markdown).toContain(
      "Prior paper · https://example.org/paper · https://doi.org/10.1000/xyz",
    );
  });

  it("renders an empty specialist report as the sentinel sentence", () => {
    expect(renderSpecialistMarkdown('{"findings": []}')).toBe(
      "No material issues identified.",
    );
  });

  it("rejects canonical findings and prose", () => {
    expect(
      renderSpecialistMarkdown(
        '{"findings":[{"id":"a","title":"T","body":"B"}]}',
      ),
    ).toBeNull();
    expect(renderSpecialistMarkdown("plain report text")).toBeNull();
  });
});

describe("renderStructuredMarkdown", () => {
  it("renders arrays of objects as tables and objects as sections", () => {
    const markdown = renderStructuredMarkdown(
      JSON.stringify({
        summary: "Two entries",
        rows: [
          { name: "a", value: 1 },
          { name: "b", value: 2 },
        ],
      }),
    );
    expect(markdown).toContain("**Summary:** Two entries");
    expect(markdown).toContain("| Name | Value |");
    expect(markdown).toContain("| a | 1 |");
  });

  it("returns null for non-object payloads", () => {
    expect(renderStructuredMarkdown("[1,2]")).toBeNull();
    expect(renderStructuredMarkdown("prose")).toBeNull();
  });
});

it("keeps source passages readable even when no criticism survives", () => {
  const result = renderSpecialistMarkdown(
    JSON.stringify({
      findings: [],
      sources: [
        {
          description: "Incorporated owners",
          quote: "Age differences were imprecise",
          url: "https://example.org/working-paper",
        },
      ],
    }),
  );
  expect(result).toContain("Source passages");
  expect(result).toContain("Incorporated owners");
  expect(result).toContain("Age differences were imprecise");
});
