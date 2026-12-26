"""Generate every Salary/collector launcher asset from one brand-button spec.

The top-left history button and all launcher/PWA icons consume
``assets/brand-button.json``.  The complete HUD tile is the icon: chamfered
dark plate, thin grey border, orange accent and white receipt glyph.

Run from the repository root:

    python scripts/generate-app-icon.py
    python scripts/generate-app-icon.py --check
"""

from __future__ import annotations

import argparse
import json
import sys
from io import BytesIO
from pathlib import Path

from PIL import Image, ImageDraw


ROOT = Path(__file__).resolve().parent.parent
SPEC_PATH = ROOT / "assets" / "brand-button.json"
VECTOR_PATH = ROOT / "android" / "res" / "drawable" / "ic_launcher_foreground.xml"
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"


def load_spec() -> dict:
    return json.loads(SPEC_PATH.read_text(encoding="utf-8"))


def number(value: float) -> str:
    return f"{value:.4f}".rstrip("0").rstrip(".")


def hex_rgba(value: str) -> tuple[int, int, int, int]:
    value = value.removeprefix("#")
    if len(value) == 6:
        return tuple(int(value[i:i + 2], 16) for i in (0, 2, 4)) + (255,)
    return tuple(int(value[i:i + 2], 16) for i in (0, 2, 4, 6))


def polygon_points(spec: dict) -> list[tuple[float, float]]:
    """Six vertices of the inset HUD frame, in 34-unit artwork coordinates."""
    tile = spec["tile"]
    size = float(tile["tileSize"] if "tileSize" in tile else tile["size"])
    chamfer = float(tile["chamfer"])
    inset = float(tile["inset"])
    top = inset
    right = size - inset
    left = inset
    bottom = size - inset
    diagonal_inset = inset * (2 ** 0.5)
    diagonal_vertex = chamfer + diagonal_inset - inset
    straight_vertex = size - chamfer - diagonal_inset + inset
    return [
        (left, top),
        (straight_vertex, top),
        (right, diagonal_vertex),
        (right, bottom),
        (diagonal_vertex, bottom),
        (left, straight_vertex),
    ]


def mapped(points: list[list[float]] | list[tuple[float, float]], spec: dict) -> list[tuple[float, float]]:
    """Map 24-unit glyph coordinates to 34-unit button artwork coordinates."""
    glyph = spec["glyph"]
    factor = float(glyph["size"]) / float(glyph["viewBox"])
    return [
        (float(glyph["x"]) + x * factor, float(glyph["y"]) + y * factor)
        for x, y in points
    ]


def render_button(size: int, spec: dict, background: str = "#000000") -> Image.Image:
    """Render the icon exactly like the adaptive foreground, then downsample.

    The HUD tile occupies the same 60/108 of the canvas as the VectorDrawable;
    the rest is the black adaptive background.
    """
    work = max(size * 4, 1024)
    adaptive = spec["adaptive"]
    factor = work * float(adaptive["tileSize"]) / float(adaptive["viewport"]) / float(spec["canvas"])
    offset = (work - float(spec["canvas"]) * factor) / 2
    image = Image.new("RGBA", (work, work), hex_rgba(background))
    draw = ImageDraw.Draw(image)

    tile = spec["tile"]
    border_width = max(1, round(float(tile["borderWidth"]) * factor))
    draw.polygon(
        [(offset + x * factor, offset + y * factor) for x, y in polygon_points(spec)],
        fill=hex_rgba(tile["fill"]),
        outline=hex_rgba(tile["border"]),
        width=border_width,
    )

    accent = spec["accent"]
    draw.rectangle(
        [
            offset + accent["x"] * factor,
            offset + accent["y"] * factor,
            offset + (accent["x"] + accent["width"]) * factor - 1,
            offset + (accent["y"] + accent["height"]) * factor - 1,
        ],
        fill=hex_rgba(accent["fill"]),
    )

    glyph = spec["glyph"]
    glyph_width = max(1, round(float(glyph["strokeWidth"]) * factor * float(glyph["size"]) / float(glyph["viewBox"])))
    stroke = hex_rgba(glyph["stroke"])
    outline = [(offset + x * factor, offset + y * factor) for x, y in mapped(glyph["outline"], spec)]
    draw.line(outline, fill=stroke, width=glyph_width, joint="curve")
    # Square caps: fill the tiny ends that Pillow omits at joins/caps.
    half = glyph_width / 2
    for x, y in outline[:-1]:
        draw.rectangle((x - half, y - half, x + half, y + half), fill=stroke)
    for segment in glyph["lines"]:
        points = [(offset + x * factor, offset + y * factor) for x, y in mapped(segment, spec)]
        draw.line(points, fill=stroke, width=glyph_width)
        for x, y in points:
            draw.rectangle((x - half, y - half, x + half, y + half), fill=stroke)

    return image.resize((size, size), Image.Resampling.LANCZOS).convert("RGB")


def vector_path(points: list[tuple[float, float]], close: bool = False) -> str:
    parts = [f"M{number(points[0][0])},{number(points[0][1])}"]
    parts.extend(f"L{number(x)},{number(y)}" for x, y in points[1:])
    if close:
        parts.append("Z")
    return " ".join(parts)


def render_vector(spec: dict) -> str:
    """Android VectorDrawable for the adaptive foreground, 108dp canvas."""
    adaptive = spec["adaptive"]
    viewport = float(adaptive["viewport"])
    tile_size = float(adaptive["tileSize"])
    scale = tile_size / float(spec["canvas"])
    offset = (viewport - tile_size) / 2
    tile = spec["tile"]
    accent = spec["accent"]
    glyph = spec["glyph"]
    glyph_scale = float(glyph["size"]) / float(glyph["viewBox"])

    frame = vector_path(polygon_points(spec), close=True)
    accent_path = (
        f"M{number(accent['x'])},{number(accent['y'])} "
        f"h{number(accent['width'])} v{number(accent['height'])} "
        f"h-{number(accent['width'])} Z"
    )
    # Keep glyph paths in their source 24-unit viewBox.  The nested group below
    # is the single place that applies x/y/size; pre-mapping these points here
    # would apply the same placement twice and shrink and offset the receipt.
    glyph_outline = vector_path(glyph["outline"], close=False)
    lines = [vector_path(line, close=False) for line in glyph["lines"]]

    indent = "    "
    parts = [
        '<?xml version="1.0" encoding="utf-8"?>',
        "<!-- Generated by scripts/generate-app-icon.py from assets/brand-button.json. -->",
        '<vector xmlns:android="http://schemas.android.com/apk/res/android"',
        '    android:width="108dp"',
        '    android:height="108dp"',
        '    android:viewportWidth="108"',
        '    android:viewportHeight="108">',
        f'    <group android:translateX="{number(offset)}" android:translateY="{number(offset)}"',
        f'        android:scaleX="{number(scale)}" android:scaleY="{number(scale)}">',
        "        <path",
        f'            android:pathData="{frame}"',
        f'            android:fillColor="{tile["fill"].upper()}"',
        f'            android:strokeColor="{tile["border"].upper()}"',
        f'            android:strokeWidth="{number(tile["borderWidth"])}"',
        '            android:strokeLineJoin="miter" />',
        "        <path",
        f'            android:pathData="{accent_path}"',
        f'            android:fillColor="{accent["fill"].upper()}" />',
        f'        <group android:translateX="{number(glyph["x"])}" android:translateY="{number(glyph["y"])}"',
        f'            android:scaleX="{number(glyph_scale)}" android:scaleY="{number(glyph_scale)}">',
        "            <path",
        f'                android:pathData="{glyph_outline}"',
        f'                android:strokeColor="{glyph["stroke"].upper()}"',
        f'                android:strokeWidth="{number(glyph["strokeWidth"])}"',
        '                android:strokeLineCap="square"',
        '                android:strokeLineJoin="miter" />',
    ]
    for line in lines:
        parts.extend([
            "            <path",
            f'                android:pathData="{line}"',
            f'                android:strokeColor="{glyph["stroke"].upper()}"',
            f'                android:strokeWidth="{number(glyph["strokeWidth"])}"',
            '                android:strokeLineCap="square" />',
        ])
    parts.extend(["        </group>", "    </group>", "</vector>", ""])
    return "\n".join(parts)


def generated_files(spec: dict) -> dict[Path, bytes]:
    files: dict[Path, bytes] = {}
    pwa = ROOT / "assets" / "icon.png"
    files[pwa] = render_png(render_button(1024, spec))
    densities = {"mdpi": 48, "hdpi": 72, "xhdpi": 96, "xxhdpi": 144, "xxxhdpi": 192}
    for density, size in densities.items():
        target = ROOT / "android" / "res" / f"mipmap-{density}" / "ic_launcher.png"
        files[target] = render_png(render_button(size, spec))
    files[VECTOR_PATH] = render_vector(spec).encode("utf-8")
    return files


def render_png(image: Image.Image) -> bytes:
    buffer = BytesIO()
    image.save(buffer, format="PNG", optimize=True)
    return buffer.getvalue()


def generated_asset_matches(existing: bytes, expected: bytes) -> bool:
    """Compare committed assets semantically across Pillow versions.

    PNG compression is not contractual: different Pillow/zlib builds can emit
    different bytes for identical pixels.  Raster assets are therefore compared
    after decoding; text/vector assets still require exact bytes.
    """
    if not expected.startswith(PNG_SIGNATURE):
        return existing == expected
    if not existing.startswith(PNG_SIGNATURE):
        return False
    try:
        with Image.open(BytesIO(existing)) as actual, Image.open(BytesIO(expected)) as wanted:
            return (
                actual.mode == wanted.mode
                and actual.size == wanted.size
                and actual.tobytes() == wanted.tobytes()
            )
    except (OSError, ValueError, SyntaxError):
        return False


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true", help="fail if committed icons differ from generated output")
    args = parser.parse_args()
    spec = load_spec()
    stale: list[str] = []
    for target, data in generated_files(spec).items():
        relative = target.relative_to(ROOT)
        if args.check:
            if not target.exists() or not generated_asset_matches(target.read_bytes(), data):
                stale.append(str(relative))
        else:
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(data)
            print(f"{relative}: {len(data)} bytes")
    if stale:
        print("Stale generated icon files: " + ", ".join(stale), file=sys.stderr)
        return 1
    if args.check:
        print("Icon assets match assets/brand-button.json.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
