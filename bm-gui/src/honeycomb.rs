//! The sample color picker: the classic "honeycomb" of a standard, fixed
//! palette — a large hexagon of hexagonal cells (white in the middle, one hue
//! per direction, stronger towards the edge) over a row of grays.

use eframe::egui::{self, Color32, Pos2, Sense, Shape, Stroke, Vec2};

use crate::palette;

/// Rings around the central cell: 6 gives the usual 127 cells.
const RINGS: i32 = 6;
/// Saturation and brightness of each ring, from the center outwards. The two
/// outer rings darken, which adds the deep colors.
const RING_SATURATION_VALUE: [(f32, f32); RINGS as usize + 1] =
    [(0.0, 1.0), (0.2, 1.0), (0.4, 1.0), (0.6, 1.0), (0.8, 1.0), (1.0, 0.88), (1.0, 0.62)];
/// Grays under the hexagon, white to black: as many as fit its width.
const GRAYS: i32 = 2 * RINGS + 1;

/// Width of a cell (its hexagons are pointed at top and bottom).
const CELL_WIDTH: f32 = 18.0;
/// Center to vertex of a cell: `CELL_WIDTH / sqrt(3)`.
const CELL_RADIUS: f32 = CELL_WIDTH * 0.577_350_3;
/// Space between the hexagon and the grays.
const GRAY_GAP: f32 = 8.0;

const HEXAGON_HEIGHT: f32 = (3 * RINGS + 2) as f32 * CELL_RADIUS;
const SIZE: Vec2 = Vec2::new(GRAYS as f32 * CELL_WIDTH, HEXAGON_HEIGHT + GRAY_GAP + 2.0 * CELL_RADIUS);

/// Every cell of a picker whose top-left corner is `origin`, as its center and
/// color: the hexagon row by row, then the grays.
fn cells(origin: Pos2) -> Vec<(Pos2, Color32)> {
    let middle = origin + Vec2::new(SIZE.x / 2.0, HEXAGON_HEIGHT / 2.0);
    let mut cells = Vec::new();
    for row in -RINGS..=RINGS {
        // Axial coordinates: `column` runs along a row, shifted half a cell per row.
        for column in (-RINGS).max(-RINGS - row)..=RINGS.min(RINGS - row) {
            let offset = Vec2::new(
                (column as f32 + row as f32 / 2.0) * CELL_WIDTH,
                row as f32 * 1.5 * CELL_RADIUS,
            );
            let ring = column.abs().max(row.abs()).max((column + row).abs()) as usize;
            let (saturation, value) = RING_SATURATION_VALUE[ring];
            let hue = (-offset.y).atan2(offset.x) / std::f32::consts::TAU;
            cells.push((middle + offset, palette::hsv_to_rgb(hue, saturation, value)));
        }
    }
    let grays_y = origin.y + HEXAGON_HEIGHT + GRAY_GAP + CELL_RADIUS;
    for i in 0..GRAYS {
        let level = (255.0 * (1.0 - i as f32 / (GRAYS - 1) as f32)).round() as u8;
        let center = Pos2::new(origin.x + (i as f32 + 0.5) * CELL_WIDTH, grays_y);
        cells.push((center, Color32::from_gray(level)));
    }
    cells
}

/// Whether `point` falls inside the cell centered at `center`.
fn contains(center: Pos2, point: Pos2) -> bool {
    let d = (point - center).abs();
    d.x <= CELL_WIDTH / 2.0 && d.y <= CELL_RADIUS - d.x * 0.577_350_3
}

fn corners(center: Pos2) -> Vec<Pos2> {
    (0..6)
        .map(|i| {
            let angle = (i as f32 * 60.0 - 90.0).to_radians();
            center + CELL_RADIUS * Vec2::new(angle.cos(), angle.sin())
        })
        .collect()
}

/// Draws the picker, marking `current` if it is one of the palette's colors,
/// and returns the color clicked on this frame.
pub fn picker(ui: &mut egui::Ui, current: Color32) -> Option<Color32> {
    let (rect, response) = ui.allocate_exact_size(SIZE, Sense::click());
    let cells = cells(rect.min);
    let under = |point: Option<Pos2>| point.and_then(|p| cells.iter().find(|(c, _)| contains(*c, p)));
    let hovered = under(response.hover_pos());

    let painter = ui.painter();
    let edge = Stroke::new(1.0, ui.visuals().window_fill);
    for &(center, color) in &cells {
        painter.add(Shape::convex_polygon(corners(center), color, edge));
    }
    // Outlines go last, over the neighbouring cells; dark under light, so
    // they show on any color.
    let marked = cells.iter().filter(|(_, color)| *color == current).chain(hovered);
    for &(center, _) in marked {
        painter.add(Shape::closed_line(corners(center), Stroke::new(3.5, Color32::BLACK)));
        painter.add(Shape::closed_line(corners(center), Stroke::new(1.5, Color32::WHITE)));
    }

    if hovered.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if !response.clicked() {
        return None;
    }
    under(response.interact_pointer_pos()).map(|&(_, color)| color)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Clicks at `pos` on a picker drawn at the window's origin.
    fn click(pos: Pos2) -> Option<Color32> {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0));
        let mut picked = None;
        let mut origin = Pos2::ZERO;
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        for events in [vec![], vec![egui::Event::PointerMoved(pos)], vec![button(true)], vec![button(false)]] {
            let raw = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
            let mut output = ctx.run_ui(raw, |ui| {
                origin = ui.cursor().min;
                picked = self::picker(ui, Color32::GRAY).or(picked);
            });
            output.textures_delta.clear();
        }
        assert_eq!(origin, Pos2::ZERO, "the click positions assume this");
        picked
    }

    #[test]
    fn the_palette_is_a_127_cell_hexagon_over_a_row_of_grays() {
        let cells = cells(Pos2::ZERO);
        let (hexagon, grays) = cells.split_at(127);
        let distinct: std::collections::HashSet<_> = hexagon.iter().map(|(_, c)| c.to_array()).collect();
        assert_eq!(distinct.len(), 127, "no color is repeated");
        assert_eq!(hexagon[63].1, Color32::WHITE, "white in the middle");
        assert_eq!(grays.len(), 13);
        assert_eq!(grays[0].1, Color32::WHITE);
        assert_eq!(grays[12].1, Color32::BLACK);
    }

    #[test]
    fn every_cell_is_inside_the_area_and_holds_only_its_own_center() {
        let area = egui::Rect::from_min_size(Pos2::ZERO, SIZE).expand(0.01);
        let cells = cells(Pos2::ZERO);
        for &(center, _) in &cells {
            assert!(corners(center).iter().all(|&p| area.contains(p)), "{center:?}");
            assert_eq!(cells.iter().filter(|(c, _)| contains(*c, center)).count(), 1);
        }
    }

    #[test]
    fn clicking_a_cell_picks_its_color() {
        let cells = cells(Pos2::ZERO);
        for &(center, color) in [&cells[0], &cells[63], &cells[126], &cells[139]] {
            assert_eq!(click(center), Some(color));
        }
    }

    #[test]
    fn clicking_between_the_cells_picks_nothing() {
        // The area's corner is outside the hexagon.
        assert_eq!(click(Pos2::new(3.0, 3.0)), None);
    }
}
