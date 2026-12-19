"""Narrow managed sidecar for Pipeline's full PaddleOCR-VL parser.

The Rust host either owns a llama.cpp service and passes an authenticated
loopback URL, or passes a verified model directory for PaddlePaddle to recognize
with directly.  This script owns only PaddleOCR's layout, recognition
orchestration, page restructuring, and normalization into a small versioned JSON
contract.  It intentionally has no package-management logic.  While it runs, it
reports progress on stdout and leaves stderr to diagnostics.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import sys
import tempfile
import threading
import time
from collections import Counter, deque
from pathlib import Path
from typing import Any


SCHEMA_VERSION = 2
BLANK_PAGE_INK_LEVEL = 48
BLANK_PAGE_INK_SHARE = 0.001
# `paddle_server.rs` shows the stdout lines that start with this in the console.
PROGRESS_PREFIX = "pipeline-progress: "
MAX_RAW_BLOCK_CHARS = 200_000
SUSPECT_BASELINE_MIN_CHARS = 200
FIGURE_REGION_BLOCK_LABELS = {"chart", "image", "figure", "chart_body", "image_body", "picture"}
FIGURE_RELATED_BLOCK_LABELS = FIGURE_REGION_BLOCK_LABELS | {"figure_title"}
TABLE_BLOCK_LABELS = {"table", "table_title"}
FIGURE_PAGE_BLOCK_LABELS = FIGURE_RELATED_BLOCK_LABELS | {
    "number", "header", "header_image", "footer", "footer_image", "paragraph_title", "vision_footnote",
}
FIGURE_ONLY_MIN_PAGE_SHARE = 0.25
# PaddleOCR's own default, which finds faint titles a stricter setting can miss.
FIGURE_TITLE_LAYOUT_THRESHOLD = 0.3
REFERENCE_LAYOUT_LABELS = {"reference", "reference_content"}
# Name the markup Paddle emits. A looser pattern reads the "<" and ">" of two
# inequalities in recognized math as one tag and deletes the text between them.
HTML_TAG = re.compile(
    r"(?is)</?(?:table|thead|tbody|tfoot|tr|td|th|div|img|span|br|sub|sup|center)\b[^<>]*>"
)
# Preserve semantic text while excluding repeated visual margins from the
# compatibility Markdown view. The structured JSON retains them.
MARKDOWN_IGNORED_LABELS = ["number", "header", "header_image", "footer", "footer_image"]
# The classes Paddle recognizes when `use_ocr_for_image_block` is on.
IMAGE_RECOGNITION_BLOCK_LABELS = {"image", "header_image", "footer_image"}
# PaddleX names these labels' crops imgs/img_in_{label}_box_{x1}_{y1}_{x2}_{y2}.jpg.
CROP_BLOCK_LABELS = {"image", "chart", "header_image", "footer_image", "seal"}
MARGIN_CROP = re.compile(r"img_in_(?:header_image|footer_image|seal)_")
IMAGE_BLOCK_TEXT = re.compile(
    r"(?is)^\s*(?:<div\b[^<>]*>)?\s*(?:<img\b[^<>]*>)?\s*(.*?)\s*(?:</div>)?\s*$"
)
DATA_TABLE_MIN_ROWS = 3
DATA_TABLE_MIN_SEPARATORS = 6
IMAGE_TEXT_MAX_LINES = 200
# `full_structure.rs` reads this key to report the regions it finds.
UNVERIFIED_IMAGE_TEXT_KEY = "unverified_image_text"
UNVERIFIED_IMAGE_TEXT_NOTICE = (
    "[Image text withheld as unverified: the recognizer returned the kind of data "
    "it makes up for plots. Read this figure from the image.]"
)


def _report_progress(message: str) -> None:
    print(f"{PROGRESS_PREFIX}{message}", flush=True)


def _counted(count: int, noun: str) -> str:
    return f"{count} {noun}{'' if count == 1 else 's'}"


def _time_left(seconds: float) -> str:
    minutes = round(seconds / 60)
    if minutes < 1:
        return "less than a minute left"
    return f"about {_counted(minutes, 'minute')} left"


class _PageProgress:
    """Count extracted pages and estimate the time left.

    `pages_finished` only moves forward, so the fine count from
    `_watch_recognition` and the coarse count of pages Paddle has returned can
    both feed it.  Recognition threads share this object.
    """

    def __init__(self, total_pages: int) -> None:
        self.marker = os.environ.get("PIPELINE_PADDLE_PAUSE")
        self.pause_lock = threading.Lock()
        self.parent = os.getppid()  # Nothing else ends a paused orphan on macOS and Linux.
        self.exit = os._exit
        self.of_total = f" of {total_pages}" if total_pages else ""
        self.total_pages = total_pages
        self.started = time.monotonic()
        self.lock = threading.RLock()
        self.watching = True
        self.reported = 0
        self.pages_before_batch = 0
        self.pages_in_batch = 0
        self.pages_done_in_batch = 0
        self.regions_left: Counter[int] = Counter()
        self.region_pages: deque[int] = deque()

    def checkpoint(self) -> None:
        if not self.marker or not os.path.exists(self.marker):
            return
        # Several workers can see one pause. Discount it once from the ETA.
        with self.pause_lock:
            start = time.monotonic()
            while os.path.exists(self.marker):
                if os.getppid() != self.parent:
                    print("Pipeline quit while the parser was paused.", file=sys.stderr, flush=True)
                    return self.exit(3)
                time.sleep(0.1)
            with self.lock:
                self.started += time.monotonic() - start

    def pages_finished(self, pages: int) -> None:
        with self.lock:
            if pages <= self.reported:
                return
            self.reported = pages
            message = f"{pages}{self.of_total} pages extracted"
            pages_left = self.total_pages - pages
            if pages_left > 0:
                seconds_per_page = (time.monotonic() - self.started) / pages
                message += f", {_time_left(seconds_per_page * pages_left)}"
            _report_progress(message)

    def begin_batch(self, pages: int, region_pages: list[int]) -> None:
        """Take one batch's pages and each region's page, in request order."""
        with self.lock:
            if not self.watching:
                return
            if not self.pages_in_batch:
                # Layout runs ahead of the first batch and alongside the rest,
                # so counting from here gives the steadier estimate.
                self.started = time.monotonic()
            self.pages_before_batch += self.pages_in_batch
            self.pages_in_batch = pages
            self.regions_left = Counter(region_pages)
            self.region_pages = deque(region_pages)
            # A page with nothing to recognize is already finished.
            self.pages_done_in_batch = pages - len(self.regions_left)
            first = self.pages_before_batch + 1
            last = self.pages_before_batch + pages
            span = f"page {first}" if first == last else f"pages {first}-{last}"
            _report_progress(
                f"recognizing {span}{self.of_total}, "
                f"{_counted(len(region_pages), 'region')}"
            )
            self.pages_finished(self.pages_before_batch + self.pages_done_in_batch)

    def next_region(self) -> int | None:
        with self.lock:
            return self.region_pages.popleft() if self.region_pages else None

    def region_finished(self, page: int | None) -> None:
        with self.lock:
            if page is None:
                return
            self.regions_left[page] -= 1
            if self.regions_left[page] == 0:
                self.pages_done_in_batch += 1
                self.pages_finished(self.pages_before_batch + self.pages_done_in_batch)

    def stop_watching(self) -> None:
        """Keep the single-page retries that follow out of the page count."""
        with self.lock:
            self.watching = False
            self.region_pages.clear()


def _watch_recognition(pipeline: Any, progress: _PageProgress, concurrency: int) -> None:
    """Count regions as recognition finishes them.

    Paddle merges queued pages into large batches and returns none of a batch
    until all of it is done, which leaves minutes of silence on a long document.
    The pinned runtime exposes these hooks for progress and pauses between
    regions. Without them we still check between pages, and the release
    qualification catches the loss of detailed progress.
    """
    inner = getattr(getattr(pipeline, "paddlex_pipeline", None), "_pipeline", None)
    recognizer = getattr(inner, "vl_rec_model", None)
    aggregate = getattr(inner, "_paddleocr_vl_aggregate_vlm_batches", None)
    if recognizer is None or aggregate is None:
        return

    def aggregate_and_begin_batch(page_results: list[Any]) -> Any:
        progress.checkpoint()
        aggregated = aggregate(page_results)
        groups = aggregated[3].values()
        progress.begin_batch(
            len(page_results),
            [page for group in groups for page, _ in group["vlm_block_ids"]],
        )
        return aggregated

    inner._paddleocr_vl_aggregate_vlm_batches = aggregate_and_begin_batch

    client = getattr(recognizer, "genai_client", None)
    if client is None:
        # Built-in recognition returns each region as it finishes.
        predict = recognizer.predict

        def predict_and_count(inputs: Any, **kwargs: Any) -> Any:
            progress.checkpoint()
            for result in predict(inputs, **kwargs):
                progress.region_finished(progress.next_region())
                yield result
                progress.checkpoint()

        recognizer.predict = predict_and_count
        return

    # A server batch comes back as one result, so count each of its requests.
    # Bound submissions too: Paddle otherwise queues the entire document
    # before its asynchronous client starts enforcing the concurrency limit.
    slots = threading.Semaphore(max(1, concurrency))
    send = client.create_chat_completion

    def send_and_count(messages: Any, **kwargs: Any) -> Any:
        slots.acquire()
        try:
            progress.checkpoint()
            page = progress.next_region()
            future = send(messages, **kwargs)
        except BaseException:
            slots.release()
            raise
        future.add_done_callback(lambda _: slots.release())
        future.add_done_callback(lambda _: progress.region_finished(page))
        return future

    client.create_chat_completion = send_and_count


def _bool(value: str) -> bool:
    normalized = value.strip().lower()
    if normalized in {"1", "true", "yes", "on"}:
        return True
    if normalized in {"0", "false", "no", "off"}:
        return False
    raise argparse.ArgumentTypeError(f"invalid boolean: {value}")


def _jsonable(value: Any) -> Any:
    if value is None or isinstance(value, (str, int, float, bool)):
        return value
    if isinstance(value, dict):
        return {str(key): _jsonable(item) for key, item in value.items()}
    if isinstance(value, (list, tuple)):
        return [_jsonable(item) for item in value]
    if hasattr(value, "tolist"):
        return _jsonable(value.tolist())
    if hasattr(value, "item"):
        try:
            return _jsonable(value.item())
        except (TypeError, ValueError):
            pass
    return str(value)


def _property(value: Any, name: str, default: Any) -> Any:
    candidate = getattr(value, name, default)
    if callable(candidate):
        candidate = candidate()
    return candidate


def _result_json(result: Any) -> dict[str, Any]:
    value = _jsonable(_property(result, "json", {}))
    if not isinstance(value, dict):
        return {}
    nested = value.get("res")
    return nested if isinstance(nested, dict) else value


def _bbox(value: Any) -> list[float]:
    value = _jsonable(value)
    if not isinstance(value, list):
        return []
    if len(value) >= 4 and all(isinstance(item, (int, float)) for item in value[:4]):
        return [float(item) for item in value[:4]]
    points = [
        point
        for point in value
        if isinstance(point, list)
        and len(point) >= 2
        and isinstance(point[0], (int, float))
        and isinstance(point[1], (int, float))
    ]
    if not points:
        return []
    xs = [float(point[0]) for point in points]
    ys = [float(point[1]) for point in points]
    return [min(xs), min(ys), max(xs), max(ys)]


def _polygon(value: Any) -> list[list[float]]:
    value = _jsonable(value)
    if not isinstance(value, list):
        return []
    points = []
    for point in value:
        if (
            isinstance(point, list)
            and len(point) >= 2
            and isinstance(point[0], (int, float))
            and isinstance(point[1], (int, float))
        ):
            points.append([float(point[0]), float(point[1])])
    return points


def _iou(left: list[float], right: list[float]) -> float:
    if len(left) != 4 or len(right) != 4:
        return 0.0
    x1 = max(left[0], right[0])
    y1 = max(left[1], right[1])
    x2 = min(left[2], right[2])
    y2 = min(left[3], right[3])
    intersection = max(0.0, x2 - x1) * max(0.0, y2 - y1)
    left_area = max(0.0, left[2] - left[0]) * max(0.0, left[3] - left[1])
    right_area = max(0.0, right[2] - right[0]) * max(0.0, right[3] - right[1])
    union = left_area + right_area - intersection
    return intersection / union if union > 0 else 0.0


def _layout_confidence(
    label: str, bbox: list[float], layout_boxes: list[dict[str, Any]]
) -> float | None:
    best_score: float | None = None
    best_overlap = -1.0
    for box in layout_boxes:
        box_label = str(box.get("label", ""))
        if label and box_label and label != box_label:
            continue
        overlap = _iou(bbox, _bbox(box.get("coordinate", box.get("bbox", []))))
        if overlap < best_overlap:
            continue
        score = box.get("score")
        if isinstance(score, (int, float)):
            best_overlap = overlap
            best_score = float(score)
    return best_score


def _plain_text(markdown: str) -> str:
    text = re.sub(r"(?s)<!--.*?-->", " ", markdown)
    text = HTML_TAG.sub(" ", text)
    text = re.sub(r"!?\[([^]]*)\]\([^)]+\)", r"\1", text)
    text = re.sub(r"(?m)^\s{0,3}(?:#{1,6}\s+|>\s*|[-+]\s+)", "", text)
    text = text.replace("*", "").replace("_", "").replace("`", "")
    return " ".join(text.split())


def _substantive_chars(text: str) -> int:
    return sum(1 for char in text if not char.isspace())


def _unverified_image_text(label: str, content: str) -> str:
    """Return recognized image text that looks made up, if any.

    `chart` regions skip recognition, but a plot labeled `image` reaches it. The
    recognizer then writes rows of pipe-separated values that the plot does not
    print, or repeats itself until it runs out of tokens. A picture of a real
    table occasionally comes back the same way, so callers keep this text under
    a label of its own instead of discarding it.
    """
    if label.lower() not in IMAGE_RECOGNITION_BLOCK_LABELS:
        return ""
    match = IMAGE_BLOCK_TEXT.match(content)
    text = match.group(1) if match else ""
    lines = [line for line in text.splitlines() if line.strip()]
    rows = sum("|" in line for line in lines)
    if (
        rows >= DATA_TABLE_MIN_ROWS
        or text.count("|") >= DATA_TABLE_MIN_SEPARATORS
        or len(lines) > IMAGE_TEXT_MAX_LINES
    ):
        return text
    return ""


def _result_text_chars(result: Any) -> int:
    """Measure recognition before cross-page restructuring can move blocks.

    Withheld image text does not count, so that it can neither hide a page that
    lost its real text nor win a retry over a result with a recovered title.
    """
    info = _jsonable(_property(result, "markdown", {}))
    markdown = ""
    if isinstance(info, dict):
        candidate = info.get("markdown_texts", info.get("text", ""))
        if isinstance(candidate, list):
            markdown = "\n\n".join(str(item) for item in candidate)
        elif candidate is not None:
            markdown = str(candidate)

    raw = _result_json(result)
    parsing = raw.get("parsing_res_list", [])
    block_text = ""
    if isinstance(parsing, list):
        contents: list[str] = []
        for block in parsing:
            if not isinstance(block, dict):
                continue
            content = block.get("block_content", block.get("content", ""))
            if isinstance(content, (dict, list)):
                contents.append(json.dumps(_jsonable(content), ensure_ascii=False))
            elif content is not None:
                label = str(block.get("block_label", block.get("label", "")))
                unverified = _unverified_image_text(label, str(content))
                markdown = markdown.replace(unverified, "", 1)
                contents.append(str(content).replace(unverified, "", 1))
        block_text = "\n\n".join(contents)

    return max(
        _substantive_chars(_plain_text(markdown)),
        _substantive_chars(_plain_text(block_text)),
    )


def _result_is_figure_related(result: Any) -> bool:
    raw = _result_json(result)
    collections: list[Any] = [raw.get("parsing_res_list", [])]
    layout = raw.get("layout_det_res", {})
    if isinstance(layout, dict):
        collections.append(layout.get("boxes", []))
    has_figure_region = False
    for collection in collections:
        if not isinstance(collection, list):
            continue
        for block in collection:
            if not isinstance(block, dict):
                continue
            label = str(
                block.get("block_label", block.get("label", ""))
            ).lower()
            if label in TABLE_BLOCK_LABELS:
                return False
            if label in FIGURE_RELATED_BLOCK_LABELS:
                has_figure_region = True
    return has_figure_region


def _result_is_figure_only(result: Any) -> bool:
    """Whether figures are the only content the layout model found on a page.

    The text layer of such a page is mostly plot labels. Those stay visible in
    the figure crops and the rendered page, while whole-page recognition would
    replace the crops with unreliable text that has lost its panel structure.
    """
    raw = _result_json(result)
    width = raw.get("width")
    height = raw.get("height")
    if not isinstance(width, (int, float)) or not isinstance(height, (int, float)):
        return False
    parsing = raw.get("parsing_res_list", [])
    layout = raw.get("layout_det_res", {})
    boxes = layout.get("boxes", []) if isinstance(layout, dict) else []
    figure_area = 0.0
    for collection in (parsing, boxes):
        if not isinstance(collection, list):
            return False
        for block in collection:
            if not isinstance(block, dict):
                continue
            label = str(block.get("block_label", block.get("label", ""))).lower()
            if label not in FIGURE_PAGE_BLOCK_LABELS:
                return False
            if collection is parsing and label in FIGURE_REGION_BLOCK_LABELS:
                bbox = _bbox(block.get("block_bbox", block.get("bbox", [])))
                if len(bbox) == 4:
                    figure_area += max(0.0, bbox[2] - bbox[0]) * max(0.0, bbox[3] - bbox[1])
    return figure_area >= FIGURE_ONLY_MIN_PAGE_SHARE * width * height


def _effective_baseline(
    baseline_chars: int | None,
    prose_chars: int | None,
    is_figure_related: bool,
    is_figure_only: bool = False,
) -> tuple[int | None, bool]:
    if is_figure_only:
        return None, False
    fragmented_visual_page = (
        baseline_chars is not None
        and baseline_chars >= SUSPECT_BASELINE_MIN_CHARS
        and prose_chars is not None
        and prose_chars < baseline_chars // 2
        and is_figure_related
    )
    if fragmented_visual_page:
        return prose_chars, True
    return baseline_chars, False


def _is_suspicious(char_count: int, baseline_chars: int | None) -> bool:
    return (
        baseline_chars is not None
        and baseline_chars >= SUSPECT_BASELINE_MIN_CHARS
        and char_count < baseline_chars // 10
    )


def _page_image(result: Any) -> Any | None:
    """Recover the page image retained by Paddle's prediction result."""
    try:
        preprocessor = result.get("doc_preprocessor_res")
    except (AttributeError, TypeError):
        preprocessor = None
    if preprocessor is not None:
        try:
            image = preprocessor.get("output_img")
        except (AttributeError, TypeError):
            image = None
        if image is not None:
            return image
    try:
        layout = result.get("layout_det_res")
    except (AttributeError, TypeError):
        layout = None
    if layout is not None:
        try:
            return layout.get("input_img")
        except (AttributeError, TypeError):
            return None
    return None


def _page_is_blank(image: Any) -> bool:
    """Whether almost nothing on the page image differs from its background.

    Only this separates a blank page from one whose recognition failed. A scan
    can carry specks, so a page need not be perfectly uniform.
    """
    if image is None:
        return False
    try:
        import numpy

        pixels = numpy.asarray(image)
        if pixels.size == 0:
            return False
        background = int(numpy.median(pixels))
        ink = numpy.abs(pixels.astype(numpy.int16) - background) > BLANK_PAGE_INK_LEVEL
        return float(ink.mean()) < BLANK_PAGE_INK_SHARE
    except Exception as error:
        print(f"Could not measure a page image: {error}", file=sys.stderr)
        return False


def _copy_page_identity(source: Any, target: Any) -> None:
    for key in ("input_path", "page_index", "page_count"):
        try:
            target[key] = source[key]
        except (KeyError, TypeError):
            continue


def _retry_page(
    pipeline: Any,
    source: Any,
    image: Any,
    args: argparse.Namespace,
    *,
    use_layout_detection: bool,
    layout_threshold: float | None = None,
) -> Any | None:
    candidates = list(
        pipeline.predict(
            input=image,
            use_layout_detection=use_layout_detection,
            prompt_label=None if use_layout_detection else "ocr",
            layout_threshold=(
                args.layout_threshold if layout_threshold is None else layout_threshold
            ),
            layout_nms=args.layout_nms,
            layout_merge_bboxes_mode=args.resolved_layout_merge_mode,
            merge_layout_blocks=args.merge_layout_blocks,
            use_ocr_for_image_block=args.ocr_image_blocks,
            format_block_content=args.format_block_content,
            max_new_tokens=args.max_new_tokens,
            temperature=_recognition_temperature(args),
            use_queues=False,
        )
    )
    if not candidates:
        return None
    candidate = candidates[0]
    _copy_page_identity(source, candidate)
    return candidate


def _recover_figure_title(
    pipeline: Any,
    original: Any,
    chars: int,
    args: argparse.Namespace,
    page_number: int,
) -> tuple[Any, int]:
    """Look again for a title missed on a sparse figure-only page.

    The whole-page fallback would supply it, but only by discarding the figure
    crops, so this keeps the layout result and retries detection alone.
    """
    image = _page_image(original)
    if image is None or args.layout_threshold <= FIGURE_TITLE_LAYOUT_THRESHOLD:
        return original, chars
    try:
        candidate = _retry_page(
            pipeline,
            original,
            image,
            args,
            use_layout_detection=True,
            layout_threshold=FIGURE_TITLE_LAYOUT_THRESHOLD,
        )
    except Exception as error:
        print(f"Page {page_number}: figure title retry failed: {error}", file=sys.stderr)
        return original, chars
    if candidate is None or not _result_is_figure_only(candidate):
        return original, chars
    candidate_chars = _result_text_chars(candidate)
    return (candidate, candidate_chars) if candidate_chars > chars else (original, chars)


def _recover_suspicious_pages(
    pipeline: Any,
    pages: list[Any],
    baselines: list[int],
    prose_baselines: list[int],
    args: argparse.Namespace,
    quality_notes: list[str],
) -> tuple[list[Any], list[int]]:
    recovered_pages = list(pages)
    source_text_chars: list[int] = []
    for index, original in enumerate(pages):
        page_number = index + 1
        baseline = baselines[index] if index < len(baselines) else None
        prose_baseline = (
            prose_baselines[index] if index < len(prose_baselines) else None
        )
        best = original
        best_chars = _result_text_chars(best)
        is_figure_only = _result_is_figure_only(original)
        effective_baseline, used_fragmented_visual_baseline = _effective_baseline(
            baseline,
            prose_baseline,
            _result_is_figure_related(original),
            is_figure_only,
        )
        if is_figure_only and _is_suspicious(best_chars, baseline):
            best, best_chars = _recover_figure_title(
                pipeline, original, best_chars, args, page_number
            )
        if _is_suspicious(best_chars, effective_baseline):
            image = _page_image(original)
            if image is None:
                quality_notes.append(
                    f"Page {page_number}: could not access Paddle's retained page image for recognition recovery."
                )
            else:
                retry_mode = (
                    "layout recognition"
                    if args.layout_detection
                    else "whole-page recognition"
                )
                for attempt in range(args.page_retries):
                    _report_progress(
                        f"Page {page_number}: retrying incomplete {retry_mode} "
                        f"({best_chars}/{baseline} substantive characters, attempt {attempt + 1}/{args.page_retries})."
                    )
                    try:
                        candidate = _retry_page(
                            pipeline,
                            original,
                            image,
                            args,
                            use_layout_detection=args.layout_detection,
                        )
                    except Exception as error:
                        print(
                            f"Page {page_number}: layout recognition retry failed: {error}",
                            file=sys.stderr,
                        )
                        candidate = None
                    if candidate is not None:
                        candidate_chars = _result_text_chars(candidate)
                        if candidate_chars > best_chars:
                            best = candidate
                            best_chars = candidate_chars
                    if not _is_suspicious(best_chars, effective_baseline):
                        quality_notes.append(
                            f"Page {page_number}: recovered incomplete recognition with a {retry_mode} retry."
                        )
                        break

                if (
                    _is_suspicious(best_chars, effective_baseline)
                    and args.layout_detection
                ):
                    _report_progress(
                        f"Page {page_number}: layout retries remained incomplete; "
                        "recovering the page with PaddleOCR-VL whole-page recognition."
                    )
                    try:
                        candidate = _retry_page(
                            pipeline,
                            original,
                            image,
                            args,
                            use_layout_detection=False,
                        )
                    except Exception as error:
                        print(
                            f"Page {page_number}: whole-page recognition recovery failed: {error}",
                            file=sys.stderr,
                        )
                        candidate = None
                    if candidate is not None:
                        candidate_chars = _result_text_chars(candidate)
                        if candidate_chars > best_chars:
                            best = candidate
                            best_chars = candidate_chars
                    if not _is_suspicious(best_chars, effective_baseline):
                        quality_notes.append(
                            f"Page {page_number}: recovered incomplete layout recognition with "
                            "PaddleOCR-VL whole-page recognition; consult the rendered page when "
                            "block-level layout matters."
                        )

        if (
            used_fragmented_visual_baseline
            and _is_suspicious(best_chars, baseline)
            and not _is_suspicious(best_chars, effective_baseline)
        ):
            note = (
                f"Page {page_number}: the PDF text layer is dominated by isolated "
                f"figure labels; completeness was checked against {prose_baseline} "
                f"prose-like characters rather than {baseline} total characters."
            )
            if note not in quality_notes:
                quality_notes.append(note)

        recovered_pages[index] = best
        source_text_chars.append(best_chars)
    return recovered_pages, source_text_chars


def _safe_asset_name(page: int, name: str, ordinal: int) -> str:
    base = Path(name).name or f"asset-{ordinal:04}.png"
    safe = re.sub(r"[^A-Za-z0-9._-]+", "-", base).strip(".-")
    if not safe:
        safe = f"asset-{ordinal:04}.png"
    return f"page-{page:04}-{ordinal:04}-{safe}"


def _markdown_images(result: Any) -> dict[Any, Any]:
    """The result's crops by original name, before _jsonable stringifies them."""
    info = _property(result, "markdown", {})
    images = info.get("markdown_images", info.get("images")) if isinstance(info, dict) else None
    return images if isinstance(images, dict) else {}


def _save_markdown_images(
    result: Any,
    page: int,
    assets_dir: Path,
    markdown: str,
    exported_names: set[str] | None = None,
) -> tuple[str, list[str], dict[str, str]]:
    info = _jsonable(_property(result, "markdown", {}))
    images = info.get("markdown_images", info.get("images")) if isinstance(info, dict) else None
    if not isinstance(images, dict):
        return markdown, [], {}
    saved: list[str] = []
    origins: dict[str, str] = {}
    raw_images = _markdown_images(result)
    for ordinal, (original_name, original_image) in enumerate(images.items(), start=1):
        original_path = Path(str(original_name))
        if exported_names and {str(original_name), original_path.name} & exported_names:
            continue
        image = raw_images.get(original_name, original_image)
        target_name = _safe_asset_name(page, str(original_name), ordinal)
        target = assets_dir / target_name
        try:
            if hasattr(image, "save"):
                image.save(target)
            elif isinstance(image, (bytes, bytearray)):
                target.write_bytes(bytes(image))
            else:
                continue
        except OSError:
            continue
        relative = f"assets/{target_name}"
        markdown = markdown.replace(str(original_name), relative)
        saved.append(relative)
        origins[str(original_name)] = origins[original_path.name] = relative
    return markdown, saved, origins


def _saved_markdown(
    result: Any,
    page: int,
    assets_dir: Path,
    show_formula_numbers: bool,
    quality_notes: list[str],
) -> tuple[str, list[str], dict[str, str]]:
    info = _jsonable(_property(result, "markdown", {}))
    fallback = ""
    if isinstance(info, dict):
        candidate = info.get("markdown_texts", info.get("text", ""))
        if isinstance(candidate, list):
            fallback = "\n\n".join(str(item) for item in candidate)
        elif candidate is not None:
            fallback = str(candidate)

    with tempfile.TemporaryDirectory(prefix=f"pipeline-paddle-page-{page:04}-") as temp:
        temp_path = Path(temp)
        try:
            result.save_to_markdown(
                save_path=temp_path, pretty=False, show_formula_number=show_formula_numbers
            )
            markdown_files = sorted(temp_path.rglob("*.md"))
            if markdown_files:
                fallback = markdown_files[0].read_text(encoding="utf-8")
            saved: list[str] = []
            origins: dict[str, str] = {}
            exported_names: set[str] = set()
            original_image_names = [str(name) for name in _markdown_images(result)]
            suffixes = {".png", ".jpg", ".jpeg", ".gif", ".webp"}
            crops = [p for p in temp_path.rglob("*") if p.is_file() and p.suffix.lower() in suffixes]
            for ordinal, source in enumerate(sorted(crops), start=1):
                target_name = _safe_asset_name(page, source.name, ordinal)
                target = assets_dir / target_name
                shutil.copy2(source, target)
                aliases = {source.relative_to(temp_path).as_posix(), source.name}
                aliases.update(
                    name for name in original_image_names if Path(name).name == source.name
                )
                exported_names.update(aliases)
                relative = f"assets/{target_name}"
                origins.update(dict.fromkeys(aliases, relative))
                by_length = sorted(aliases, key=len, reverse=True)
                alias = next((alias for alias in by_length if alias in fallback), source.name)
                fallback = fallback.replace(alias, relative)
                saved.append(relative)
            fallback, property_assets, property_origins = _save_markdown_images(
                result, page, assets_dir, fallback, exported_names
            )
            origins.update(property_origins)
            return fallback.strip(), sorted(set(saved + property_assets)), origins
        except Exception as error:  # Paddle result writers vary by patch release.
            quality_notes.append(
                f"Page {page}: PaddleOCR markdown export fell back to the in-memory result ({error})."
            )
            fallback, saved, origins = _save_markdown_images(result, page, assets_dir, fallback)
            return fallback.strip(), saved, origins


def _normalize_page(
    result: Any,
    ordinal: int,
    assets_dir: Path,
    show_formula_numbers: bool,
    quality_notes: list[str],
) -> dict[str, Any]:
    raw = _result_json(result)
    raw_page = raw.get("page_index")
    page = int(raw_page) + 1 if isinstance(raw_page, int) else ordinal
    markdown, page_assets, origins = _saved_markdown(
        result, page, assets_dir, show_formula_numbers, quality_notes
    )
    layout = raw.get("layout_det_res", {})
    layout_boxes = layout.get("boxes", []) if isinstance(layout, dict) else []
    if not isinstance(layout_boxes, list):
        layout_boxes = []
    parsing = raw.get("parsing_res_list", [])
    if not isinstance(parsing, list):
        parsing = []

    blocks: list[dict[str, Any]] = []
    for fallback_order, item in enumerate(parsing, start=1):
        if not isinstance(item, dict):
            continue
        label = str(item.get("block_label", item.get("label", "text")))
        content_value = item.get("block_content", item.get("content", ""))
        if isinstance(content_value, (dict, list)):
            content = json.dumps(_jsonable(content_value), ensure_ascii=False)
        else:
            content = str(content_value or "")
        unverified_text = _unverified_image_text(label, content)
        if unverified_text:
            content = content.replace(unverified_text, UNVERIFIED_IMAGE_TEXT_NOTICE, 1)
            if unverified_text in markdown:
                markdown = markdown.replace(unverified_text, UNVERIFIED_IMAGE_TEXT_NOTICE, 1)
            elif label.lower() not in MARKDOWN_IGNORED_LABELS:
                # An empty page falls back to the cleaned blocks below, so text
                # the export wrote differently still cannot reach the document.
                markdown = ""
        raw_bbox = item.get("block_bbox", item.get("bbox", []))
        bbox = _bbox(raw_bbox)
        polygon = _polygon(raw_bbox)
        order_value = item.get("block_order", item.get("order", fallback_order))
        order = int(order_value) if isinstance(order_value, (int, float)) else fallback_order
        block_id = item.get("block_id", fallback_order)
        confidence = _layout_confidence(label, bbox, layout_boxes)
        # A block's crop is one it names, or PaddleX's name for its label and box.
        refs = [a or b for a, b in re.findall(r'src="([^"]+)"|!\[[^\]]*\]\(([^)\s]+)\)', content)]
        if label in CROP_BLOCK_LABELS and len(bbox) == 4:
            refs.append("imgs/img_in_{}_box_{}_{}_{}_{}.jpg".format(label, *map(int, bbox)))
        found = (origins.get(ref) or origins.get(Path(ref).name) for ref in refs)
        block_assets = list(dict.fromkeys(asset for asset in found if asset))
        raw_block = _jsonable(item)
        if unverified_text:
            raw_block["block_content" if "block_content" in raw_block else "content"] = content
            raw_block[UNVERIFIED_IMAGE_TEXT_KEY] = unverified_text
        encoded_raw = json.dumps(raw_block, ensure_ascii=False)
        if len(encoded_raw) > MAX_RAW_BLOCK_CHARS:
            raw_block = {"truncated": True, "block_label": label, "block_order": order}
        blocks.append(
            {
                "block_id": f"paddle-full-page-{page:04}-block-{str(block_id)}",
                "role": label,
                "block_label": label,
                "markdown": content,
                "text": _plain_text(content),
                "boundary": None,
                "note_marker": None,
                "order": order,
                "bbox": bbox,
                "polygon": polygon,
                "confidence": confidence,
                "asset_files": block_assets,
                "raw": raw_block,
            }
        )
    blocks.sort(key=lambda block: (block["order"], block["block_id"]))
    # Unnamed body crops go to unnamed figure blocks in reading order, and only
    # when the counts agree; a margin crop such as a logo never does.
    claimed = {asset for block in blocks for asset in block["asset_files"]}
    spare = [a for a in page_assets if a not in claimed and not MARGIN_CROP.search(a)]
    unclaimed = [
        b for b in blocks if not b["asset_files"] and b["block_label"].lower() in FIGURE_REGION_BLOCK_LABELS
    ]
    if len(spare) == len(unclaimed):
        for block, asset in zip(unclaimed, spare):
            block["asset_files"] = [asset]
    if not markdown:
        markdown = "\n\n".join(
            block["markdown"] for block in blocks if block["markdown"].strip()
        )
    width = raw.get("width")
    height = raw.get("height")
    return {
        "number": page,
        "markdown": markdown,
        "width": int(width) if isinstance(width, (int, float)) and width > 0 else None,
        "height": int(height) if isinstance(height, (int, float)) and height > 0 else None,
        "blocks": blocks,
    }


def _layout_labels(model_dir: Path) -> list[str]:
    """Read the layout model's class order from its exported configuration."""
    try:
        config = (model_dir / "inference.yml").read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return []
    match = re.search(r"(?m)^label_list:\r?\n((?:- .+\r?\n?)+)", config)
    if not match:
        return []
    return [line[2:].strip() for line in match.group(1).splitlines()]


def _layout_merge_mode(mode: str, labels: list[str]) -> str | dict[int, str]:
    """Resolve the merge setting so that it cannot remove a bibliography.

    The model draws a `reference` box around a whole list and a
    `reference_content` box around each entry. Paddle always discards
    `reference` boxes later, so `large`, which keeps only the outer box, would
    lose every entry. Paddle keys its per-class modes by the containing class.
    """
    if mode != "large" or not REFERENCE_LAYOUT_LABELS.issubset(labels):
        return mode
    return {
        index: "union" if label in REFERENCE_LAYOUT_LABELS else mode
        for index, label in enumerate(labels)
    }


def _recognition_temperature(args: argparse.Namespace) -> float | None:
    # Built-in recognition is deterministic and warns on every call if given one.
    return None if args.native_model_dir else 0.0


def _recognition_options(args: argparse.Namespace) -> dict[str, Any]:
    if args.native_model_dir:
        return {"vl_rec_model_dir": args.native_model_dir}
    return {
        "vl_rec_backend": "llama-cpp-server",
        "vl_rec_server_url": args.server_url,
        "vl_rec_max_concurrency": args.concurrency,
        "vl_rec_api_model_name": args.server_model,
        "vl_rec_api_key": args.api_key or None,
    }


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser()
    parser.add_argument("--probe", action="store_true")
    parser.add_argument("--warm-layout", action="store_true")
    parser.add_argument("--input")
    parser.add_argument("--output")
    parser.add_argument("--assets-dir")
    parser.add_argument("--layout-model-dir")
    parser.add_argument("--native-model-dir", default="")
    parser.add_argument("--server-url", default="http://127.0.0.1:9/v1")
    parser.add_argument("--server-model", default="paddleocr-vl-1.8")
    parser.add_argument("--api-key", default=os.environ.get("PIPELINE_PADDLE_API_KEY", ""))
    parser.add_argument("--concurrency", type=int, default=1)
    parser.add_argument("--max-new-tokens", type=int, default=4096)
    parser.add_argument("--page-retries", type=int, default=1)
    parser.add_argument("--baseline-chars", default="[]")
    parser.add_argument("--baseline-prose-chars", default="[]")
    parser.add_argument("--layout-detection", type=_bool, default=True)
    parser.add_argument("--layout-threshold", type=float, default=0.3)
    parser.add_argument("--layout-nms", type=_bool, default=True)
    parser.add_argument("--layout-merge-bboxes-mode", choices=("large", "small", "union"), default="large")
    parser.add_argument("--merge-layout-blocks", type=_bool, default=True)
    parser.add_argument("--ocr-image-blocks", type=_bool, default=True)
    parser.add_argument("--format-block-content", type=_bool, default=True)
    parser.add_argument("--merge-tables", type=_bool, default=True)
    parser.add_argument("--relevel-titles", type=_bool, default=True)
    parser.add_argument("--show-formula-numbers", type=_bool, default=True)
    return parser


def _baseline_counts(raw: str) -> list[int]:
    try:
        values = json.loads(raw)
        return [int(value) for value in values] if isinstance(values, list) else []
    except (TypeError, ValueError):
        return []


def main() -> int:
    args = _parser().parse_args()
    try:
        import paddleocr
        from paddleocr import PaddleOCRVL
    except Exception as error:
        print(f"PaddleOCR import failed: {error}", file=sys.stderr)
        return 2

    version = str(getattr(paddleocr, "__version__", "unknown"))
    if args.probe and not args.warm_layout:
        print(json.dumps({"ok": True, "paddleocr": version}))
        return 0
    if not args.layout_model_dir:
        print("--layout-model-dir is required", file=sys.stderr)
        return 2
    layout_model_dir = Path(args.layout_model_dir)
    required_model_files = ("inference.json", "inference.yml", "inference.pdiparams")
    if not layout_model_dir.is_dir() or any(
        not (layout_model_dir / name).is_file() for name in required_model_files
    ):
        print("The managed layout model is incomplete", file=sys.stderr)
        return 2
    if args.native_model_dir and not Path(args.native_model_dir).is_dir():
        print("The managed recognition model is incomplete", file=sys.stderr)
        return 2

    args.resolved_layout_merge_mode = _layout_merge_mode(
        args.layout_merge_bboxes_mode, _layout_labels(layout_model_dir)
    )
    legacy = version == "3.7.0"
    pipeline = PaddleOCRVL(
        pipeline_version="v1.6" if legacy else "v1.8",
        device="cpu",
        **_recognition_options(args),
        layout_detection_model_dir=str(layout_model_dir),
        use_layout_detection=args.layout_detection,
        layout_threshold=args.layout_threshold,
        layout_nms=args.layout_nms,
        layout_merge_bboxes_mode=args.resolved_layout_merge_mode,
        merge_layout_blocks=args.merge_layout_blocks,
        use_ocr_for_image_block=args.ocr_image_blocks,
        format_block_content=args.format_block_content,
        markdown_ignore_labels=MARKDOWN_IGNORED_LABELS,
        use_queues=True,
    )
    if args.warm_layout:
        print(json.dumps({"ok": True, "paddleocr": version, "layout_ready": True}))
        return 0
    if not args.input or not args.output or not args.assets_dir:
        print("--input, --output, and --assets-dir are required", file=sys.stderr)
        return 2

    output_path = Path(args.output)
    assets_dir = Path(args.assets_dir)
    output_path.parent.mkdir(parents=True, exist_ok=True)
    assets_dir.mkdir(parents=True, exist_ok=True)
    baselines = _baseline_counts(args.baseline_chars)
    prose_baselines = _baseline_counts(args.baseline_prose_chars)
    _report_progress("parser ready, reading the PDF")
    progress = _PageProgress(len(baselines))
    progress.checkpoint()
    _watch_recognition(pipeline, progress, args.concurrency)
    pages = []
    for page in pipeline.predict_iter(
        input=args.input,
        max_new_tokens=args.max_new_tokens,
        temperature=_recognition_temperature(args),
    ):
        progress.checkpoint()
        pages.append(page)
        progress.pages_finished(len(pages))
    progress.stop_watching()
    quality_notes: list[str] = []
    pages, source_text_chars = _recover_suspicious_pages(
        pipeline, pages, baselines, prose_baselines, args, quality_notes
    )
    # Restructuring can move blocks between pages, so read the images first.
    blank_pages = {
        number
        for number, (page, chars) in enumerate(zip(pages, source_text_chars), start=1)
        if chars == 0 and _page_is_blank(_page_image(page))
    }
    progress.checkpoint()
    _report_progress("assembling the document")
    # PaddleOCR 3.8's wrapper omits the option to disable a separate, lazy
    # model download on multi-page PDFs. Keep restructuring entirely offline.
    processor = pipeline if legacy else pipeline.paddlex_pipeline
    pages = list(
        processor.restructure_pages(
            pages,
            merge_tables=args.merge_tables,
            relevel_titles=args.relevel_titles,
            concatenate_pages=False,
            **({} if legacy else {"use_doc_postprocess": False}),
        )
    )
    normalized = []
    for ordinal, result in enumerate(pages, start=1):
        progress.checkpoint()
        normalized.append(_normalize_page(result, ordinal, assets_dir, args.show_formula_numbers, quality_notes))
    normalized.sort(key=lambda page: page["number"])
    for page in normalized:
        page_number = page["number"]
        if 1 <= page_number <= len(source_text_chars):
            page["source_text_chars"] = source_text_chars[page_number - 1]
        if page_number in blank_pages:
            page["blank_page"] = True
    if not normalized:
        raise RuntimeError("PaddleOCR returned no pages")
    document = {
        "schema_version": SCHEMA_VERSION,
        "parser": "paddleocr-vl-full",
        "parser_version": version,
        "settings": {
            "layout_detection": args.layout_detection,
            "layout_threshold": args.layout_threshold,
            "layout_nms": args.layout_nms,
            "layout_merge_bboxes_mode": args.layout_merge_bboxes_mode,
            "merge_layout_blocks": args.merge_layout_blocks,
            "ocr_image_blocks": args.ocr_image_blocks,
            "format_block_content": args.format_block_content,
            "merge_tables": args.merge_tables,
            "relevel_titles": args.relevel_titles,
            "show_formula_numbers": args.show_formula_numbers,
        },
        "quality_notes": quality_notes,
        "pages": normalized,
    }
    output_path.write_text(
        json.dumps(document, ensure_ascii=False, indent=2), encoding="utf-8"
    )
    print(json.dumps({"ok": True, "pages": len(normalized), "paddleocr": version}))
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except KeyboardInterrupt:
        raise SystemExit(130)
    except Exception as error:
        print(f"PaddleOCR full parser failed: {error}", file=sys.stderr)
        raise SystemExit(1)
