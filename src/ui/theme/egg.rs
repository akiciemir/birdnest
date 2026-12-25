use eframe::egui::epaint::{CubicBezierShape, EllipseShape, PathShape};
use eframe::egui::{Color32, Painter, Pos2, Sense, Stroke, Ui, Vec2, pos2, vec2};
use iroh::EndpointId;

/// Shell and speckles.
const SHELLS: [(Color32, Color32); 6] = [
    (EGG, Color32::from_rgb(0x27, 0x4b, 0x52)),
    (
        Color32::from_rgb(0xd8, 0xcd, 0xb8),
        Color32::from_rgb(0x5b, 0x44, 0x33),
    ),
    (
        Color32::from_rgb(0xa9, 0xab, 0x82),
        Color32::from_rgb(0x3c, 0x3d, 0x25),
    ),
    (
        Color32::from_rgb(0xa3, 0xc4, 0xb2),
        Color32::from_rgb(0x5a, 0x3e, 0x33),
    ),
    (
        Color32::from_rgb(0xc0, 0x8a, 0x66),
        Color32::from_rgb(0x4a, 0x26, 0x18),
    ),
    (
        Color32::from_rgb(0xb9, 0xc3, 0xcc),
        Color32::from_rgb(0x37, 0x42, 0x4c),
    ),
];

const EGG: Color32 = Color32::from_rgb(0x79, 0xb9, 0xbe);

/// An egg without speckles. The ones with speckles belong to people.
pub fn egg(ui: &mut Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(egg_size(width), Sense::hover());
    paint_shell(ui.painter(), &egg_outline(), rect.min, width, EGG);
}

pub fn egg_size(width: f32) -> Vec2 {
    vec2(width, width * 1.27)
}

pub fn person(ui: &mut Ui, id: &EndpointId, width: f32) {
    let (rect, _) = ui.allocate_exact_size(egg_size(width), Sense::hover());
    paint_person(ui.painter(), id, rect.min, width);
}

/// The key decides about shell and speckles, so a person always has the same egg.
pub fn paint_person(painter: &Painter, id: &EndpointId, min: Pos2, width: f32) {
    let outline = egg_outline();
    let [a, b, c, d, e, f, g, h, shell, ..] = *id.as_bytes();
    let (shell, speckle) = SHELLS[usize::from(shell) % SHELLS.len()];
    paint_shell(painter, &outline, min, width, shell);

    // Xorshift: the same numbers on every device.
    let mut state = u64::from_le_bytes([a, b, c, d, e, f, g, h]) | 1;
    let mut random = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 40) as f32 / (1 << 24) as f32
    };
    let scale = width / 100.0;
    for _ in 0..40 + (random() * 30.0) as usize {
        // Most of them lie around the thick end.
        let ring = random() < 0.6;
        let (top, height, size) = if ring {
            (76.0, 44.0, 6.0)
        } else {
            (12.0, 100.0, 3.4)
        };
        let center = pos2(6.0 + random() * 88.0, top + random() * height);
        let across = 1.4 + random() * size;
        let radius = vec2(across, across * (0.6 + random() * 0.5));
        let color = speckle.gamma_multiply(0.45 + random() * 0.5);
        let edges = [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y];
        if edges
            .iter()
            .all(|&edge| holds(&outline, center + edge * radius))
        {
            let center = min + center.to_vec2() * scale;
            painter.add(EllipseShape::filled(center, radius * scale, color));
        }
    }
}

fn paint_shell(painter: &Painter, outline: &[Pos2], min: Pos2, width: f32, color: Color32) {
    let at = |p: &Pos2| min + p.to_vec2() * (width / 100.0);
    let points = outline.iter().map(at).collect();
    painter.add(PathShape::convex_polygon(points, color, Stroke::NONE));
}

/// Whether a point is inside. The outline runs clockwise.
fn holds(outline: &[Pos2], point: Pos2) -> bool {
    let next = outline.iter().cycle().skip(1);
    outline.iter().zip(next).all(|(&from, &to)| {
        let (side, way) = (to - from, point - from);
        side.x * way.y >= side.y * way.x
    })
}

/// 100 wide and 127 high.
fn egg_outline() -> Vec<Pos2> {
    let corners = [
        [(50.0, 2.0), (76.0, 2.0), (98.0, 44.0), (98.0, 76.0)],
        [(98.0, 76.0), (98.0, 106.0), (77.0, 125.0), (50.0, 125.0)],
        [(50.0, 125.0), (23.0, 125.0), (2.0, 106.0), (2.0, 76.0)],
        [(2.0, 76.0), (2.0, 44.0), (24.0, 2.0), (50.0, 2.0)],
    ];
    let curve = |points: [(f32, f32); 4]| {
        let points = points.map(|(x, y)| pos2(x, y));
        CubicBezierShape::from_points_stroke(points, false, Color32::TRANSPARENT, Stroke::NONE)
    };
    let steps = |curve: CubicBezierShape| (0..24).map(move |i| curve.sample(i as f32 / 24.0));
    corners.map(curve).into_iter().flat_map(steps).collect()
}

#[cfg(test)]
mod tests;
