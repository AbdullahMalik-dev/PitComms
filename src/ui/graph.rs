//! Telemetry graphs drawn with the egui painter. Solid lines only, no fills or gradients.

use super::theme::*;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Shape, Stroke, Vec2};

pub struct Trace<'a> {
    pub label: &'a str,
    pub values: &'a [f32],
    pub color: Color32,
}

pub struct Marker {
    pub dist: f32,
    pub color: Color32,
}

/// One graph over lap distance. `turns` are (distance, label) pairs drawn along the top edge.
pub fn plot(
    ui: &mut egui::Ui,
    title: &str,
    height: f32,
    grid: &[f32],
    traces: &[Trace],
    y_range: (f32, f32),
    markers: &[Marker],
    turns: &[(f32, String)],
) {
    ui.label(egui::RichText::new(title).strong());
    let (resp, painter) = ui.allocate_painter(Vec2::new(ui.available_width(), height), egui::Sense::hover());
    let r = resp.rect;
    painter.rect_filled(r, 0.0, BG);
    let edge = Stroke::new(1.0, BORDER);
    for seg in [[r.left_top(), r.right_top()], [r.right_top(), r.right_bottom()], [r.right_bottom(), r.left_bottom()], [r.left_bottom(), r.left_top()]] {
        painter.line_segment(seg, edge);
    }
    let (x0, x1) = (grid.first().copied().unwrap_or(0.0), grid.last().copied().unwrap_or(1.0).max(1.0));
    let (y0, y1) = (y_range.0, if y_range.1 > y_range.0 { y_range.1 } else { y_range.0 + 1.0 });
    let px = |d: f32| r.left() + (d - x0) / (x1 - x0).max(1.0) * r.width();
    let py = |v: f32| r.bottom() - ((v - y0) / (y1 - y0)).clamp(0.0, 1.0) * r.height();
    let faint = Stroke::new(1.0, SURFACE);
    for k in 1..4 {
        let y = r.top() + r.height() * k as f32 / 4.0;
        painter.line_segment([Pos2::new(r.left(), y), Pos2::new(r.right(), y)], faint);
    }
    if y0 < 0.0 && y1 > 0.0 {
        painter.line_segment([Pos2::new(r.left(), py(0.0)), Pos2::new(r.right(), py(0.0))], Stroke::new(1.0, BORDER));
    }
    for (d, label) in turns {
        let x = px(*d);
        painter.line_segment([Pos2::new(x, r.top()), Pos2::new(x, r.bottom())], faint);
        painter.text(Pos2::new(x + 2.0, r.top() + 1.0), Align2::LEFT_TOP, label, FontId::monospace(11.0), MUTED);
    }
    for m in markers {
        let x = px(m.dist);
        painter.line_segment([Pos2::new(x, r.top() + 14.0), Pos2::new(x, r.bottom())], Stroke::new(2.0, m.color));
    }
    for t in traces {
        let n = t.values.len().min(grid.len());
        if n < 2 {
            continue;
        }
        let pts: Vec<Pos2> = (0..n).map(|i| Pos2::new(px(grid[i]), py(t.values[i]))).collect();
        painter.add(Shape::line(pts, Stroke::new(1.6, t.color)));
    }
    // Legend and axis range, top right.
    let mut lx = r.right() - 6.0;
    for t in traces.iter().rev() {
        let g = painter.text(Pos2::new(lx, r.bottom() - 4.0), Align2::RIGHT_BOTTOM, t.label, FontId::proportional(12.0), t.color);
        lx = g.left() - 12.0;
    }
    painter.text(Pos2::new(r.left() + 4.0, r.bottom() - 4.0), Align2::LEFT_BOTTOM, format!("{y0:.1} to {y1:.1}"), FontId::monospace(11.0), MUTED);
    if let Some(h) = resp.hover_pos().filter(|p| r.contains(*p)) {
        let d = x0 + (h.x - r.left()) / r.width() * (x1 - x0);
        let i = ((d - x0) / (grid.get(1).copied().unwrap_or(5.0) - x0).max(1.0)).round() as usize;
        painter.line_segment([Pos2::new(h.x, r.top()), Pos2::new(h.x, r.bottom())], Stroke::new(1.0, MUTED));
        let mut text = format!("{d:.0} m");
        for t in traces {
            if let Some(v) = t.values.get(i.min(t.values.len().saturating_sub(1))) {
                text += &format!("   {} {:.2}", t.label, v);
            }
        }
        let tr = Rect::from_min_size(Pos2::new(r.left() + 4.0, r.top() + 16.0), Vec2::new(r.width() - 8.0, 14.0));
        painter.text(tr.left_top(), Align2::LEFT_TOP, text, FontId::monospace(12.0), TEXT);
    }
}

pub fn range_of(sets: &[&[f32]], pad: f32) -> (f32, f32) {
    let mut lo = f32::MAX;
    let mut hi = f32::MIN;
    for s in sets {
        for v in s.iter() {
            lo = lo.min(*v);
            hi = hi.max(*v);
        }
    }
    if lo > hi {
        return (0.0, 1.0);
    }
    (lo - pad, hi + pad)
}
