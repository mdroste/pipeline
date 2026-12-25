// A formula as plain text, for screen readers, copied text and tables of contents.
// It imports nothing, so a page can use it without loading KaTeX.

const READABLE_SYMBOLS: Record<string, string> = {
  alpha: "α",
  beta: "β",
  gamma: "γ",
  delta: "δ",
  epsilon: "ε",
  varepsilon: "ε",
  theta: "θ",
  lambda: "λ",
  mu: "μ",
  nu: "ν",
  xi: "ξ",
  pi: "π",
  rho: "ρ",
  sigma: "σ",
  tau: "τ",
  phi: "φ",
  varphi: "φ",
  chi: "χ",
  psi: "ψ",
  omega: "ω",
  infty: "∞",
  partial: "∂",
  nabla: "∇",
  sum: "Σ",
  prod: "Π",
  int: "∫",
  leq: "≤",
  geq: "≥",
  neq: "≠",
  times: "×",
  cdot: "·",
  approx: "≈",
  to: "→",
};

export function latexToReadableText(expression: string): string {
  let readable = expression.trim();
  for (let pass = 0; pass < 4; pass += 1) {
    const previous = readable;
    readable = readable
      .replace(/\\frac\s*\{([^{}]*)\}\s*\{([^{}]*)\}/g, "($1)/($2)")
      .replace(/\\sqrt\s*\{([^{}]*)\}/g, "√($1)")
      .replace(
        /\\(?:text|textnormal|textrm|textup|operatorname)\s*\{([^{}]*)\}/g,
        "$1",
      );
    if (readable === previous) break;
  }
  readable = readable
    .replace(/\\label\s*\{[^{}]*\}/g, "")
    .replace(/\\(?:left|right|displaystyle)\b/g, "")
    .replace(/\\(?:quad|qquad)\b|\\[,;!]/g, " ")
    .replace(/\\([A-Za-z]+)/g, (_match, command: string) => {
      return READABLE_SYMBOLS[command] ?? command;
    })
    .replace(/_\{([^{}]*)\}/g, "_($1)")
    .replace(/\^\{([^{}]*)\}/g, "^($1)")
    .replace(/\\\\/g, "; ")
    .replace(/[{}&]/g, "")
    .replace(/\s+/g, " ")
    .trim();
  return readable || "Unrendered formula";
}
