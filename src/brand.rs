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

fn points_attr(points: &[(f64, f64)]) -> String {
    points
        .iter()
        .map(|(x, y)| format!("{x:.4},{y:.4}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn source_points_attr(points: &[[f64; 2]]) -> String {
    let points = points.iter().map(|&[x, y]| (x, y)).collect::<Vec<_>>();
    points_attr(&points)
}

fn glyph_placement(spec: &BrandSpec) -> String {
    format!(
        "translate({} {}) scale({:.6})",
        spec.glyph.x,
        spec.glyph.y,
        spec.glyph.size / spec.glyph.view_box
    )
}

/// Full 34-unit HUD tile used by the history button.  The same JSON feeds the
/// Android VectorDrawable and every raster fallback icon.
#[component]
pub fn BrandButtonArtwork(#[props(default)] active: bool) -> Element {
    let spec = spec();
    let frame = points_attr(&frame_points(spec));
    // The glyph polylines stay in their source 24-unit viewBox.  The <g>
    // transform below is the only place that applies x/y/size; pre-mapping
    // these points as well would shrink and offset the receipt in the button.
    let outline = source_points_attr(&spec.glyph.outline);
    let lines = spec
        .glyph
        .lines
        .iter()
        .map(|line| source_points_attr(line))
        .collect::<Vec<_>>();

    let (tile_fill, tile_border, glyph_stroke): (&str, &str, &str) = if active {
        ("#1e140e", "#b7641a", &spec.accent.fill)
    } else {
        (&spec.tile.fill, &spec.tile.border, &spec.glyph.stroke)
    };
    let glyph_transform = glyph_placement(spec);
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
        // Glyph paths stay in the 24-unit source viewBox; the single inner
        // group maps them into the tile. Pre-mapped path data here would be
        // transformed twice and make the launcher receipt too small/off-centre.
        assert!(vector.contains(
            "android:pathData=\"M5,4 L19,4 L19,20 L15.5,18 L12,20 L8.5,18 L5,20 L5,4\""
        ));
        assert!(vector.contains("android:translateX=\"8\" android:translateY=\"8\""));
        assert!(vector.contains("android:scaleX=\"0.75\" android:scaleY=\"0.75\""));
        assert!(!vector.contains("android:pathData=\"M11.75,11"));
        assert_eq!(vector.matches("<group ").count(), 2);
    }

    #[test]
    fn header_uses_shared_artwork_and_brand_tile_css() {
        let source = include_str!("main.rs");
        let css = include_str!("../assets/automata.css");
        assert!(source.contains("BrandButtonArtwork { active: open == ActiveWindow::History }"));
        assert!(css.contains(".header > .icon-btn svg.brand-tile"));
        assert!(css.contains("width: 34px;"));
    }

    #[test]
    fn glyph_geometry_uses_source_points_and_one_placement() {
        let spec = spec();
        assert_eq!(
            source_points_attr(&spec.glyph.outline),
            "5.0000,4.0000 19.0000,4.0000 19.0000,20.0000 15.5000,18.0000 12.0000,20.0000 8.5000,18.0000 5.0000,20.0000 5.0000,4.0000"
        );
        let lines = spec
            .glyph
            .lines
            .iter()
            .map(|line| source_points_attr(line))
            .collect::<Vec<_>>();
        assert_eq!(
            lines,
            [
                "8.5000,8.0000 15.5000,8.0000",
                "8.5000,11.5000 15.5000,11.5000",
                "8.5000,15.0000 12.7000,15.0000",
            ]
        );
        // The source points above must receive this placement exactly once.
        assert_eq!(glyph_placement(spec), "translate(8 8) scale(0.750000)");
    }
}
