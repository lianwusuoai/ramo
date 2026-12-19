//! 界面图标。全部是本项目原创，用线段、圆和多边形直接画，不用图片和字体图标。
//!
//! 每个图标画在以 `c` 为中心、约 18×18 的方框里，线宽 1.5，颜色跟随文字。
//! 风格是细线条、圆头，和系统工具栏图标的轻重相近。

use eframe::egui::{self, Color32, Pos2, Stroke, pos2, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Icon {
    Undo,
    Redo,
    Topic,
    Subtopic,
    Relationship,
    Summary,
    Boundary,
    Callout,
    Marker,
    Insert,
    Export,
    ZoomIn,
    ZoomOut,
    Fit,
    Inspector,
    Outline,
    Map,
    Pitch,
    Review,
}

fn rounded(p: &egui::Painter, c: Pos2, w: f32, h: f32, r: f32, s: Stroke) {
    p.rect_stroke(
        egui::Rect::from_center_size(c, vec2(w, h)),
        r,
        s,
        egui::StrokeKind::Middle,
    );
}

fn dashed_rect(p: &egui::Painter, rect: egui::Rect, s: Stroke) {
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
        rect.left_top(),
    ];
    p.extend(egui::Shape::dashed_line(&corners, s, 2.5, 2.0));
}

fn bezier(p: &egui::Painter, points: [Pos2; 3], s: Stroke) {
    p.add(egui::epaint::QuadraticBezierShape::from_points_stroke(
        points,
        false,
        Color32::TRANSPARENT,
        s,
    ));
}

/// 画一个图标。
pub(crate) fn paint(p: &egui::Painter, c: Pos2, color: Color32, icon: Icon) {
    let s = Stroke::new(1.5, color);
    let at = |x: f32, y: f32| c + vec2(x, y);
    let line = |x: f32, y: f32, u: f32, v: f32| {
        p.line_segment([at(x, y), at(u, v)], s);
    };
    match icon {
        Icon::Undo | Icon::Redo => {
            let d = if icon == Icon::Undo { 1.0 } else { -1.0 };
            line(-7. * d, -3., -3. * d, -7.);
            line(-7. * d, -3., -3. * d, 1.);
            bezier(p, [at(-7. * d, -3.), at(8. * d, -4.), at(2. * d, 7.)], s);
        }
        Icon::Topic => {
            rounded(p, at(0., -2.), 14., 8., 3., s);
            line(0., 2., 0., 6.);
            line(-3., 6., 3., 6.);
        }
        Icon::Subtopic => {
            rounded(p, at(-4., -5.), 8., 5., 2., s);
            line(-6., -2.5, -6., 5.);
            line(-6., 5., -1., 5.);
            rounded(p, at(4., 5.), 8., 5., 2., s);
        }
        Icon::Relationship => {
            p.circle_stroke(at(-6., 5.), 2.5, s);
            p.circle_stroke(at(6., 5.), 2.5, s);
            bezier(p, [at(-5., 2.5), at(0., -12.), at(5., 2.5)], s);
            line(5., 2.5, 2.5, 0.);
            line(5., 2.5, 6., -0.5);
        }
        Icon::Summary => {
            for y in [-6., 0., 6.] {
                line(-8., y, -2., y);
            }
            // 右侧的花括号。
            bezier(p, [at(0., -7.), at(3., -7.), at(3., -3.)], s);
            bezier(p, [at(3., -3.), at(3., 0.), at(6., 0.)], s);
            bezier(p, [at(6., 0.), at(3., 0.), at(3., 3.)], s);
            bezier(p, [at(3., 3.), at(3., 7.), at(0., 7.)], s);
            line(6., 0., 8.5, 0.);
        }
        Icon::Boundary => {
            dashed_rect(p, egui::Rect::from_center_size(c, vec2(17., 15.)), s);
            line(-4., -2., 4., -2.);
            line(-4., 2., 2., 2.);
        }
        Icon::Callout => {
            let pts = vec![
                at(-8., -7.),
                at(8., -7.),
                at(8., 3.),
                at(-1., 3.),
                at(-5., 7.),
                at(-5., 3.),
                at(-8., 3.),
            ];
            p.add(egui::Shape::closed_line(pts, s));
        }
        Icon::Marker => {
            p.circle_stroke(c, 7.5, s);
            line(-3.5, 0., -1., 3.);
            line(-1., 3., 4., -3.);
        }
        Icon::Insert => {
            rounded(p, c, 16., 16., 4., s);
            line(-4., 0., 4., 0.);
            line(0., -4., 0., 4.);
        }
        Icon::Export => {
            p.add(egui::Shape::line(
                vec![
                    at(-4., -2.),
                    at(-7., -2.),
                    at(-7., 8.),
                    at(7., 8.),
                    at(7., -2.),
                    at(4., -2.),
                ],
                s,
            ));
            line(0., -8., 0., 4.);
            line(0., -8., -3., -5.);
            line(0., -8., 3., -5.);
        }
        Icon::ZoomIn | Icon::ZoomOut => {
            p.circle_stroke(at(-2., -2.), 6., s);
            line(2.5, 2.5, 7.5, 7.5);
            line(-5., -2., 1., -2.);
            if icon == Icon::ZoomIn {
                line(-2., -5., -2., 1.);
            }
        }
        Icon::Fit => {
            for (x, y) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
                line(7. * x, 7. * y, 3. * x, 7. * y);
                line(7. * x, 7. * y, 7. * x, 3. * y);
            }
        }
        Icon::Inspector => {
            rounded(p, c, 17., 14., 2.5, s);
            line(2., -7., 2., 7.);
            for y in [-3., 0., 3.] {
                line(4., y, 6., y);
            }
        }
        Icon::Outline => {
            for (y, x) in [(-5., -7.), (0., -3.), (5., -3.)] {
                p.circle_filled(at(x, y), 1.2, color);
                line(x + 3., y, 8., y);
            }
        }
        Icon::Map => {
            rounded(p, c, 7., 5., 2., s);
            line(3.5, 0., 6., -5.);
            line(3.5, 0., 6., 5.);
            line(-3.5, 0., -6., -5.);
            line(-3.5, 0., -6., 5.);
            for (x, y) in [(7., -5.), (7., 5.), (-7., -5.), (-7., 5.)] {
                p.circle_filled(at(x, y), 1.3, color);
            }
        }
        Icon::Pitch => {
            rounded(p, c, 17., 12., 2.5, s);
            let pts = vec![at(-2., -3.), at(3.5, 0.), at(-2., 3.)];
            p.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Review => {
            // 四角星：代表 Agent；右下的对勾代表审阅。
            let star = vec![
                at(-3., -8.),
                at(-1.5, -4.5),
                at(2., -3.),
                at(-1.5, -1.5),
                at(-3., 2.),
                at(-4.5, -1.5),
                at(-8., -3.),
                at(-4.5, -4.5),
            ];
            p.add(egui::Shape::closed_line(star, s));
            line(1., 4., 3.5, 6.5);
            line(3.5, 6.5, 8., 1.);
        }
    }
}

/// 图标按钮的方框大小（不含文字）。
pub(crate) const BOX: f32 = 28.0;

/// 把一个图标画在矩形 `rect` 的左上方框里（工具栏、菜单里用）。
pub(crate) fn paint_in(p: &egui::Painter, rect: egui::Rect, color: Color32, icon: Icon) {
    paint(
        p,
        pos2(rect.center().x, rect.top() + BOX / 2.0),
        color,
        icon,
    );
}
