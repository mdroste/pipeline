# Combine the Comparisons

Each report below compares one table or figure in the paper with the code that writes it. Combine their findings into one list.

COMPARISONS:
{step:compare}

- Keep each finding that quotes both the paper and the code. Drop one that lacks either quote.
- Merge findings only when they are the same mismatch, such as one clustering choice reported for two tables that the same command writes. Keep the evidence of each.
- Do not add findings, strengthen a claim, or change a quote.

Order findings by severity, then in the paper's order. Populate the supplied findings-v2 schema with `schema_version: 2` and reproduce its taxonomy exactly. For every finding:

- assign its 1-based global `rank` and a stable descriptive `id` that is not an ordinal;
- keep its `title`, `category`, `severity`, and `confidence`, and set `verification_status: unverified`;
- list in `reviewer_ids` the report id of each comparison it came from, as the run's file list shows it in brackets, such as `compare/item_001`;
- carry over `problem`, `consequence`, and `recommended_action`;
- carry over its evidence: each item keeps its locator and `quote`, uses `verification_status: unverified`, and says in `description` whether it quotes the paper or the code.

When no comparison reported a finding, or none ran, return an empty `findings` list. Return only the schema artifact: no summary or prose outside it.
