"""Each figure block of a page keeps its own image crop."""

from __future__ import annotations

import tempfile
import types
from pathlib import Path


def _img(name: str) -> str:
    """An image block as PaddleX formats it with block formatting on."""
    return f'<div style="text-align: center;"><img src="imgs/{name}" alt="Image" width="47%" /></div>'


def _page(blocks: list[tuple[str, list[int], str]], crops: list[str]) -> types.SimpleNamespace:
    def save_to_markdown(save_path: Path, **_: object) -> None:
        images = Path(save_path, "imgs")
        images.mkdir()
        for name in crops:
            Path(images, name).write_bytes(name.encode())
        Path(save_path, "page.md").write_text(
            "\n\n".join(f"![](imgs/{name})" for name in crops), encoding="utf-8"
        )

    return types.SimpleNamespace(
        json={
            "res": {
                "page_index": 0,
                "width": 1224,
                "height": 1584,
                "parsing_res_list": [
                    {"block_label": label, "block_bbox": bbox, "block_content": content}
                    for label, bbox, content in blocks
                ],
            }
        },
        markdown={"markdown_texts": ""},
        save_to_markdown=save_to_markdown,
    )


def _crops_by_label(sidecar, page: types.SimpleNamespace) -> list[tuple[str, list[str]]]:
    notes: list[str] = []
    with tempfile.TemporaryDirectory() as assets:
        result = sidecar._normalize_page(page, 1, Path(assets), True, notes)
    assert notes == [], notes
    return [
        (block["block_label"], [name.split("-", 3)[3] for name in block["asset_files"]])
        for block in result["blocks"]
    ]


def check_figure_crops(sidecar) -> None:
    image = "img_in_image_box_300_100_800_400.jpg"
    chart = "img_in_chart_box_95_500_900_900.jpg"
    # File-name order puts the chart first; reading order puts the image first.
    page = _page(
        [("image", [300, 100, 800, 400], _img(image)), ("chart", [95, 500, 900, 900], _img(chart))],
        [image, chart],
    )
    assert _crops_by_label(sidecar, page) == [("image", [image]), ("chart", [chart])]

    # Coordinates with different digit counts sort as text, not numbers.
    upper = "img_in_image_box_400_100_800_400.jpg"
    lower = "img_in_image_box_95_600_900_900.jpg"
    page = _page(
        [("image", [400, 100, 800, 400], _img(upper)), ("image", [95, 600, 900, 900], _img(lower))],
        [upper, lower],
    )
    assert _crops_by_label(sidecar, page) == [("image", [upper]), ("image", [lower])]

    # A journal logo's content names no file; its crop is found by label and
    # box, and never goes to the figure.
    logo = "img_in_header_image_box_50_20_150_60.jpg"
    page = _page(
        [("header_image", [50.0, 20.0, 150.0, 60.0], "Journal"), ("image", [300, 100, 800, 400], "")],
        [logo, image],
    )
    assert _crops_by_label(sidecar, page) == [("header_image", [logo]), ("image", [image])]

    # Crops named some other way pair with figure blocks only when the counts agree.
    page = _page([("image", [300, 100, 800, 400], "")], ["figure-a.jpg"])
    assert _crops_by_label(sidecar, page) == [("image", ["figure-a.jpg"])]
    page = _page([("image", [300, 100, 800, 400], "")], ["figure-a.jpg", "figure-b.jpg"])
    assert _crops_by_label(sidecar, page) == [("image", [])]
