// Let KaTeX wrap inline math in justified prose and fit oversized formulas
// to the column. Remeasure when the print width changes.
(function () {
  const equations = [];
  document.querySelectorAll(".katex").forEach(function (equation) {
    const display = equation.parentElement.classList.contains("katex-display");
    const content = display ? equation.parentElement : equation;
    const box = document.createElement(display ? "div" : "span");
    box.className = "pipeline-math" + (display ? " pipeline-math-display" : "");
    content.replaceWith(box);
    box.appendChild(content);
    // Multiple stacked fractions are hard to read at inline size. Keep
    // adjacent punctuation with the expression when it gets its own line.
    if (
      !display &&
      box.closest(".finding p") &&
      equation.querySelectorAll(".mfrac").length > 1
    ) {
      box.classList.add("pipeline-math-display");
      // End the preceding line so WebKit won't justify a few words
      // across the entire column above the displayed fraction.
      const previous = box.previousSibling || box.parentElement.previousSibling;
      if (previous?.textContent.trim())
        box.before(document.createElement("br"));
      const next = box.nextSibling || box.parentElement.nextSibling;
      if (next?.nodeType === Node.TEXT_NODE && /^[.,;:]/.test(next.data)) {
        box.append(next.data[0]);
        next.deleteData(0, 1);
      }
    }
    equations.push({ box: box, equation: equation });
  });

  function fitEquations() {
    equations.forEach(function (item) {
      item.box.classList.remove("pipeline-math-wrap");
      item.equation.style.fontSize = "";
    });
    const wrappable = [];
    equations.forEach(function (item) {
      const available = item.box.clientWidth;
      const width = item.equation.getBoundingClientRect().width;
      // clientWidth rounds the box to a whole CSS pixel.
      if (available > 0 && Math.round(width) > available) {
        const size = parseFloat(getComputedStyle(item.equation).fontSize);
        // Leave a pixel for fractional layout rounding at the page edge.
        item.equation.style.fontSize = (size * (available - 1)) / width + "px";
      } else if (
        !item.box.classList.contains("pipeline-math-display") &&
        item.box.closest(".finding p, .report-body > p")
      ) {
        wrappable.push(item.box);
      }
    });
    // Restore KaTeX's operator breakpoints after measuring the unbroken
    // expressions. Oversized equations retain their fitted boxes.
    for (const box of wrappable) box.classList.add("pipeline-math-wrap");
  }

  window.addEventListener("beforeprint", fitEquations);
  window.addEventListener("afterprint", fitEquations);
  window.addEventListener("resize", fitEquations);
  window.pipelineFitEquations = fitEquations;
})();
