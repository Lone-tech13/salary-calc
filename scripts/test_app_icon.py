"""Geometry regressions for the shared Salary/collector brand artwork.

The header SVG and the Android VectorDrawable both place a 24-unit glyph in a
34-unit tile with one translate+scale transform.  Applying that placement to
already mapped points shrinks the receipt and moves it down and to the right.
These tests inspect the rendered resources, not just the source coordinates.
"""

from __future__ import annotations

import importlib.util
import re
import unittest
import xml.etree.ElementTree as ET
from io import BytesIO
from pathlib import Path

from PIL import Image


ROOT = Path(__file__).resolve().parent.parent
GENERATOR_PATH = ROOT / "scripts" / "generate-app-icon.py"


def load_generator():
    spec = importlib.util.spec_from_file_location("generate_app_icon", GENERATOR_PATH)
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(module)
    return module


def vector_attr(element: ET.Element, name: str) -> str | None:
    for key, value in element.attrib.items():
        if key == name or key.endswith("}" + name):
            return value
    return None


def path_points(data: str) -> list[tuple[float, float]]:
    # Generated receipt paths contain only absolute moveto/lineto coordinates.
    numbers = [float(number) for number in re.findall(r"-?\d+(?:\.\d+)?", data)]
    if len(numbers) % 2:
        raise AssertionError(f"Expected coordinate pairs in pathData: {data}")
    return list(zip(numbers[::2], numbers[1::2]))


class AndroidGlyphGeometryTest(unittest.TestCase):
    def test_android_vector_centres_glyph_without_double_scaling(self):
        generator = load_generator()
        spec = generator.load_spec()
        root = ET.fromstring(generator.render_vector(spec))
        self.assertEqual(root.attrib["{http://schemas.android.com/apk/res/android}viewportWidth"], "108")

        groups = list(root)
        self.assertEqual([group.tag for group in groups], ["group"])
        outer = groups[0]
        outer_tx = float(vector_attr(outer, "translateX"))
        outer_ty = float(vector_attr(outer, "translateY"))
        outer_scale = float(vector_attr(outer, "scaleX"))
        self.assertEqual(float(vector_attr(outer, "scaleY")), outer_scale)

        glyph_groups = list(outer.findall("group"))
        self.assertEqual(len(glyph_groups), 1, "The glyph must have exactly one placement transform")
        glyph_group = glyph_groups[0]
        inner_tx = float(vector_attr(glyph_group, "translateX"))
        inner_ty = float(vector_attr(glyph_group, "translateY"))
        inner_sx = float(vector_attr(glyph_group, "scaleX"))
        inner_sy = float(vector_attr(glyph_group, "scaleY"))

        paths = list(glyph_group.findall("path"))
        self.assertEqual(len(paths), 1 + len(spec["glyph"]["lines"]))
        final_points: list[tuple[float, float]] = []
        for path in paths:
            self.assertEqual(vector_attr(path, "strokeColor"), spec["glyph"]["stroke"].upper())
            self.assertEqual(float(vector_attr(path, "strokeWidth")), spec["glyph"]["strokeWidth"])
            for x, y in path_points(vector_attr(path, "pathData")):
                placed_x = inner_tx + x * inner_sx
                placed_y = inner_ty + y * inner_sy
                final_points.append((
                    outer_tx + placed_x * outer_scale,
                    outer_ty + placed_y * outer_scale,
                ))

        # Report geometry in the canonical 34x34 tile, after all real transforms
        # in the generated VectorDrawable have been composed.
        tile_points = [((x - outer_tx) / outer_scale, (y - outer_ty) / outer_scale) for x, y in final_points]
        min_x = min(x for x, _ in tile_points)
        max_x = max(x for x, _ in tile_points)
        min_y = min(y for _, y in tile_points)
        max_y = max(y for _, y in tile_points)
        self.assertAlmostEqual((min_x + max_x) / 2, 17.0, places=3)
        self.assertAlmostEqual((min_y + max_y) / 2, 17.0, places=3)
        self.assertAlmostEqual(max_x - min_x, 10.5, places=3)
        self.assertAlmostEqual(max_y - min_y, 12.0, places=3)


class RasterGlyphGeometryTest(unittest.TestCase):
    def test_pwa_png_glyph_is_centred_in_the_canvas(self):
        image = Image.open(ROOT / "assets" / "icon.png").convert("RGB")
        width, height = image.size
        white = [
            (x, y)
            for y in range(height)
            for x in range(width)
            if min(image.getpixel((x, y))) > 200
        ]
        xs = [x for x, _ in white]
        ys = [y for _, y in white]
        self.assertAlmostEqual((min(xs) + max(xs)) / 2, width / 2, delta=1.0)
        self.assertAlmostEqual((min(ys) + max(ys)) / 2, height / 2, delta=1.0)


class GeneratedAssetCheckTest(unittest.TestCase):
    def test_check_compares_png_pixels_not_compressor_bytes(self):
        generator = load_generator()
        image = generator.render_button(48, generator.load_spec())
        optimized = generator.render_png(image)
        other_encoder_settings = BytesIO()
        image.save(other_encoder_settings, format="PNG", compress_level=1)
        reencoded = other_encoder_settings.getvalue()

        self.assertNotEqual(optimized, reencoded, "test needs differently encoded PNG bytes")
        self.assertTrue(generator.generated_asset_matches(reencoded, optimized))

        changed = image.copy()
        changed.putpixel((0, 0), (255, 0, 0))
        changed_bytes = generator.render_png(changed)
        self.assertFalse(generator.generated_asset_matches(changed_bytes, optimized))
        self.assertFalse(generator.generated_asset_matches(b"not a png", optimized))


if __name__ == "__main__":
    unittest.main()
