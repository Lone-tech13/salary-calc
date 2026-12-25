//! Canonical drawing of the top-left history button.
//!
//! The header and the launcher/PWA icon generator both read
//! `assets/brand-button.json`.  Keeping the complete tile geometry in one
//! place prevents the launcher icon from drifting away from the button again.

use dioxus::prelude::*;
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BrandSpec {
    canvas: f64,
    tile: Tile,
    accent: Accent,
    glyph: Glyph,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tile {
    size: f64,
    chamfer: f64,
    inset: f64,
    fill: String,
    border: String,
    border_width: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Accent {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    fill: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Glyph {
    x: f64,
    y: f64,
    size: f64,
    view_box: f64,
    stroke: String,
    stroke_width: f64,
    outline: Vec<[f64; 2]>,
    lines: Vec<Vec<[f64; 2]>>,
}

fn spec() -> &'static BrandSpec {
    static SPEC: OnceLock<BrandSpec> = OnceLock::new();
    SPEC.get_or_init(|| {
        serde_json::from_str(include_str!("../assets/brand-button.json"))
            .expect("assets/brand-button.json must contain valid brand geometry")
    })
}

fn frame_points(spec: &BrandSpec) -> Vec<(f64, f64)> {
    let tile = &spec.tile;
    let size = tile.size;
    let chamfer = tile.chamfer;
    let inset = tile.inset;
    let diagonal_inset = inset * 2f64.sqrt();
    let diagonal_vertex = chamfer + diagonal_inset - inset;
    let straight_vertex = size - chamfer - diagonal_inset + inset;
    vec![
        (inset, inset),
        (straight_vertex, inset),
        (size - inset, diagonal_vertex),
        (size - inset, size - inset),
        (diagonal_vertex, size - inset),
        (inset, straight_vertex),
    ]
}

fn mapped(points: &[[f64; 2]], spec: &BrandSpec) -> Vec<(f64, f64)> {
    let glyph = &spec.glyph;
    let scale = glyph.size / glyph.view_box;
    points
        .iter()
        .map(|[x, y]| (glyph.x + x * scale, glyph.y + y * scale))
        .collect()
}

fn points_attr(points: &[(f64, f64)]) -> String {
    points
        .iter()
        .map(|(x, y)| format!("{x:.4},{y:.4}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Full 34-unit HUD tile used by the history button.  The same JSON feeds the
/// Android VectorDrawable and every raster fallback icon.
#[component]
pub fn BrandButtonArtwork(#[props(default)] active: bool) -> Element {
    let spec = spec();
    let frame = points_attr(&frame_points(spec));
    let outline = points_attr(&mapped(&spec.glyph.outline, spec));
    let lines = spec
        .glyph
        .lines
        .iter()
        .map(|line| points_attr(&mapped(line, spec)))
        .collect::<Vec<_>>();

    let (tile_fill, tile_border, glyph_stroke): (&str, &str, &str) = if active {
        ("#1e140e", "#b7641a", &spec.accent.fill)
    } else {
        (&spec.tile.fill, &spec.tile.border, &spec.glyph.stroke)
    };
    let glyph_transform = format!(
        "translate({} {}) scale({:.6})",
        spec.glyph.x,
        spec.glyph.y,
        spec.glyph.size / spec.glyph.view_box
    );
    let view_box = format!("0 0 {} {}", spec.canvas, spec.canvas);
    let canvas = format!("{}", spec.canvas);

    rsx! {
        svg {
            class: "brand-tile",
            view_box: "{view_box}",
            width: "{canvas}",
            height: "{canvas}",
            fill: "none",
            polygon {
                points: "{frame}",
                fill: "{tile_fill}",
                stroke: "{tile_border}",
                stroke_width: "{spec.tile.border_width}",
                stroke_linejoin: "miter",
            }
            rect {
                x: "{spec.accent.x}",
                y: "{spec.accent.y}",
                width: "{spec.accent.width}",
                height: "{spec.accent.height}",
                fill: "{spec.accent.fill}",
            }
            g { transform: "{glyph_transform}",
                polyline {
                    points: "{outline}",
                    fill: "none",
                    stroke: "{glyph_stroke}",
                    stroke_width: "{spec.glyph.stroke_width}",
                    stroke_linecap: "square",
                    stroke_linejoin: "miter",
                }
                for line in lines {
                    polyline {
                        points: "{line}",
                        fill: "none",
                        stroke: "{glyph_stroke}",
                        stroke_width: "{spec.glyph.stroke_width}",
                        stroke_linecap: "square",
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_button_contains_full_hud_tile_and_receipt() {
        let spec = spec();
        assert_eq!(spec.canvas, 34.0);
        assert_eq!(spec.tile.size, 34.0);
        assert_eq!(spec.tile.chamfer, 8.0);
        assert_eq!(spec.tile.fill, "#0a0a0c");
        assert_eq!(spec.tile.border, "#363637");
        assert_eq!(spec.accent.fill, "#ff8a1f");
        assert_eq!((spec.accent.width, spec.accent.height), (13.0, 2.0));
        assert_eq!(spec.glyph.stroke, "#f1f1f3");
        assert_eq!(spec.glyph.size, 18.0);
        assert_eq!(spec.glyph.outline.len(), 8);
        assert_eq!(spec.glyph.lines.len(), 3);
        assert_eq!(frame_points(spec).len(), 6);
    }

    #[test]
    fn launcher_vector_is_generated_from_the_same_tile_not_an_orange_glyph_only() {
        let vector = include_str!("../android/res/drawable/ic_launcher_foreground.xml");
        assert!(vector.contains("M0.5,0.5 L25.7929,0.5 L33.5,8.2071 L33.5,33.5 L8.2071,33.5 L0.5,25.7929 Z"));
        assert!(vector.contains("android:fillColor=\"#0A0A0C\""));
        assert!(vector.contains("android:strokeColor=\"#363637\""));
        assert!(vector.contains("android:fillColor=\"#FF8A1F\""));
        assert!(vector.contains("android:strokeColor=\"#F1F1F3\""));
        assert!(vector.contains("android:scaleX=\"1.7647\""));
    }

    #[test]
    fn header_uses_shared_artwork_and_brand_tile_css() {
        let source = include_str!("main.rs");
        let css = include_str!("../assets/automata.css");
        assert!(source.contains("BrandButtonArtwork { active: open == ActiveWindow::History }"));
        assert!(css.contains(".header > .icon-btn svg.brand-tile"));
        assert!(css.contains("width: 34px;"));
    }
}
