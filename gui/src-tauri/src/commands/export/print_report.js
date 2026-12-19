// Present the sanitized report before KaTeX runs. Move existing nodes so
// headings, emphasis, warnings and the original quality ledger survive.
(function () {
  const body = document.querySelector(".report-body");
  const masthead = document.querySelector(".report-masthead");
  const element = (tag, className, text) => {
    const node = document.createElement(tag);
    node.className = className;
    if (text) node.textContent = text;
    return node;
  };
  const labelOf = (p) =>
    p?.firstChild?.nodeName === "STRONG"
      ? p.firstElementChild.textContent.trim()
      : "";

  const details = element("section", "run-details");
  if (masthead) {
    const fields = Array.from(masthead.querySelectorAll(":scope > p"));
    const subject = fields.find((p) => labelOf(p) === "Document:");
    const review = fields.find((p) =>
      ["Review:", "Workflow:"].includes(labelOf(p)),
    );
    if (subject) {
      const identity = element("p", "identity");
      identity.append(element("strong", "", "Pipeline"));
      if (review) {
        review.firstElementChild.remove();
        const kind = element("span", "review-kind");
        kind.append(...review.childNodes);
        identity.append(kind);
        review.remove();
      }
      subject.firstElementChild.remove();
      const title = element("h1", "");
      title.append(...subject.childNodes);
      subject.remove();
      masthead.querySelector(":scope > h1")?.remove();
      masthead.prepend(identity, title);
    }
    for (const p of fields) {
      if (["Token usage:", "Models / providers:"].includes(labelOf(p)))
        details.append(p);
    }
  }

  const status = body.querySelector(":scope > blockquote:first-child");
  if (status && labelOf(status.firstElementChild) === "Status:") {
    status.classList.add("review-status");
    const tail = status.firstElementChild.lastChild;
    if (tail.nodeType === Node.TEXT_NODE) {
      tail.data = tail.data.replace(
        / Coverage and limitations are reported below\.$/,
        "",
      );
      // Only mark an unqualified completion. Preserve all caution text.
      const label = status.firstElementChild.firstChild;
      const completed = tail.data.match(/^\s*Completed\.(?=\s|$)/);
      if (completed && tail.previousSibling === label) {
        tail.deleteData(0, completed[0].length);
        label.textContent = "Completed";
        label.classList.add("completed");
        if (tail.data.trim()) label.classList.add("with-notes");
      }
    }
    if (status.nextElementSibling?.matches("hr"))
      status.nextElementSibling.remove();
  }

  const headings = Array.from(
    body.querySelectorAll(":scope > .comment-header"),
  );
  const contents = element("nav", "contents");
  contents.id = "contents";
  const contentsTitle = element("h2", "", "Contents");
  contentsTitle.append(
    element(
      "span",
      "comment-count",
      headings.length === 1 ? "1 comment" : headings.length + " comments",
    ),
  );
  contents.append(contentsTitle);
  for (const [index, heading] of headings.entries()) {
    const section = element("section", "finding");
    section.id = "finding-" + index;
    heading.before(section);
    section.append(heading);
    while (
      section.nextElementSibling &&
      !section.nextElementSibling.matches(".comment-header,h1,h2,h3,hr")
    ) {
      const next = section.nextElementSibling;
      if (
        next.matches("p") &&
        /^(Problem|Consequence|Recommended action)[.:]$/.test(labelOf(next))
      ) {
        const label = next.firstElementChild;
        label.classList.add("label");
        label.textContent = label.textContent.trim().slice(0, -1);
        if (label.textContent === "Recommended action")
          next.classList.add("action");
      }
      section.append(next);
    }
    const number = heading.querySelector(".comment-num");
    const link = element(
      "a",
      "comment-num",
      number.textContent.padStart(2, "0"),
    );
    link.href = "#contents";
    number.replaceWith(link);
    const entry = element("a", "contents-entry");
    entry.href = "#" + section.id;
    entry.append(
      element("span", "comment-num", link.textContent),
      heading.querySelector(".comment-title").textContent,
    );
    contents.append(entry);
  }
  if (headings.length) {
    const first = body.firstElementChild;
    if (status?.classList.contains("review-status")) {
      let last = status;
      while (last.nextElementSibling?.matches("blockquote"))
        last = last.nextElementSibling;
      last.after(contents);
    } else if (first?.matches("h1")) first.after(contents);
    else body.prepend(contents);
  }

  // Only collect the trailing generated section. Custom headings and their
  // text stay in the report even if the review has no numbered findings.
  const lastHeading = Array.from(body.querySelectorAll(":scope > h2")).pop();
  if (lastHeading?.textContent.trim() === "Quality and limitations") {
    if (lastHeading.previousElementSibling?.matches("hr"))
      lastHeading.previousElementSibling.remove();
    const quality = element("section", "quality");
    lastHeading.before(quality);
    while (quality.nextElementSibling)
      quality.append(quality.nextElementSibling);
    if (quality.lastElementChild.matches("hr"))
      quality.lastElementChild.remove();
    if (details.childElementCount) quality.append(details);
  } else if (details.childElementCount) body.append(details);
})();
