//! Glyphs drawn in code for the page-orientation and artboard-layout toggles.

use craft::ui::contract::MemoProps;
use craft::ui::primitives::Glyph;
use craft::ui::style::UiTokens;
use egui::{Painter, Pos2, Rect, Shape, Stroke, vec2};

/// The glyphs' line: 1.2 pt at Regular, following Preferences › User Interface › Icon Weight.
fn line(tokens: &UiTokens) -> f32 {
    1.2 * crate::theme::icon_line_share(tokens.stroke.icon)
}

/// A portrait or landscape sheet with a folded corner. The selected look is the button's own.
#[derive(MemoProps)]
pub struct PageGlyph {
    /// The sheet lies wide.
    pub landscape: bool,
}

impl Glyph for PageGlyph {
    fn paint(&self, painter: &Painter, tokens: &UiTokens, rect: Rect, color: egui::Color32, _mirrored: bool) {
        let size = if self.landscape { vec2(16.0, 12.0) } else { vec2(12.0, 16.0) };
        let page = Rect::from_center_size(rect.center(), size);
        let fold = 4.0;
        let stroke = Stroke::new(line(tokens), color);
        let outline =
            vec![page.left_top(), page.right_top() - vec2(fold, 0.0), page.right_top() + vec2(0.0, fold), page.right_bottom(), page.left_bottom()];
        painter.add(Shape::closed_line(outline, stroke));
        let corner = vec![page.right_top() - vec2(fold, 0.0), page.right_top() + vec2(-fold, fold), page.right_top() + vec2(0.0, fold)];
        painter.add(Shape::line(corner, stroke));
    }
}

/// Small artboards in the grid cells `tiles` (column, row), faded, and over them their order as a
/// line from a dot on the first to an arrowhead on the last.
#[derive(MemoProps)]
pub struct LayoutGlyph {
    /// The cells, in the order of the artboards.
    pub tiles: &'static [(u8, u8)],
}

impl Glyph for LayoutGlyph {
    fn paint(&self, painter: &Painter, tokens: &UiTokens, rect: Rect, color: egui::Color32, _mirrored: bool) {
        let tiles = self.tiles;
        // Cells at most half the room a side: a row's artboards stand tall, a column's lie flat.
        let room = rect.width().min(rect.height()) * 20.0 / 26.0;
        let (cols, rows) = tiles.iter().fold((1u8, 1u8), |(c, r), &(x, y)| (c.max(x.saturating_add(1)), r.max(y.saturating_add(1))));
        let cell = vec2((room / f32::from(cols)).min(room / 2.0), (room / f32::from(rows)).min(room / 2.0));
        let origin = rect.center() - vec2(f32::from(cols) * cell.x, f32::from(rows) * cell.y) / 2.0;
        let centre = |&(x, y): &(u8, u8)| origin + vec2((f32::from(x) + 0.5) * cell.x, (f32::from(y) + 0.5) * cell.y);
        for tile in tiles {
            painter.rect_filled(Rect::from_center_size(centre(tile), cell - vec2(2.0, 2.0)), 1.0, color.gamma_multiply(0.35));
        }
        let path: Vec<Pos2> = tiles.iter().map(centre).collect();
        if let ([first, ..], [.., from, to]) = (path.as_slice(), path.as_slice()) {
            let (first, from, to) = (*first, *from, *to);
            let dir = (to - from).normalized();
            let side = dir.rot90() * 2.5;
            let head = vec![to + dir * 1.5, to - dir * 2.5 + side, to - dir * 2.5 - side];
            painter.circle_filled(first, 1.6, color);
            painter.add(Shape::line(path, Stroke::new(line(tokens), color)));
            painter.add(Shape::convex_polygon(head, color, Stroke::NONE));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::line;
    use crate::theme::app_sizes;
    use craft::ui::runtime::env::{Env, RootEnv};
    use craft::ui::testing::Fixture;
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn page_and_layout_glyphs_follow_icon_weight() {
        let drawn = |weight: f64| {
            let seen = Rc::new(Cell::new(None));
            let seen_in = Rc::clone(&seen);
            let mut fixture = Fixture::new(move |ui| seen_in.set(Some(line(&Env::of(ui).tokens))));
            let mut root = RootEnv::new();
            root.sizes = app_sizes(weight);
            fixture.root(root);
            fixture.frame(vec![]);
            seen.get().expect("the fixture drew a frame")
        };
        let (regular, bold) = (drawn(100.0), drawn(130.0));
        assert!((regular - 1.2).abs() < 1e-4, "Regular keeps the glyphs' own line: {regular}");
        assert!((bold - 1.3 * 1.2).abs() < 1e-3, "Bold draws 130 %: {bold}");
    }
}
