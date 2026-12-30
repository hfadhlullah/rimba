//! The geometry of a rounded, clipped window shape, the same on every system.

use crate::xsurface::XRectangle;

/// How far row `dy` (rows from the nearest horizontal edge, 0 = the edge row) of a rounded
/// corner of radius `r` is pulled in.
pub fn corner_inset(r: i32, dy: i32) -> i32 {
    let d = (r - dy) as f32 - 0.5;
    (r as f32 - ((r * r) as f32 - d * d).max(0.0).sqrt()).round() as i32
}

/// Row insets of a rounded rectangle: for each pixel row, how far the left and right edges
/// are pulled in. `corners` bits: 1 top-left, 2 top-right, 4 bottom-right, 8 bottom-left.
fn row_insets(w: i32, h: i32, r: i32, corners: i32) -> Vec<(i32, i32)> {
    let r = r.min(w / 2).min(h / 2).max(0);
    let inset = |dy: i32| corner_inset(r, dy);
    (0..h)
        .map(|y| {
            let (mut l, mut rr) = (0, 0);
            if y < r {
                if corners & 1 != 0 {
                    l = inset(y);
                }
                if corners & 2 != 0 {
                    rr = inset(y);
                }
            }
            if y >= h - r {
                let dy = h - 1 - y;
                if corners & 8 != 0 {
                    l = inset(dy);
                }
                if corners & 4 != 0 {
                    rr = inset(dy);
                }
            }
            (l, rr)
        })
        .collect()
}

/// The rectangles of a rounded rectangle clipped to `x >= clip_left`, one per run of rows with
/// the same insets (the pieces of an X shape region).
pub fn shape_rects(w: i32, h: i32, radius: i32, corners: i32, clip_left: i32) -> Vec<XRectangle> {
    let rows = row_insets(w, h, radius, corners);
    let mut rects: Vec<XRectangle> = Vec::new();
    let mut y0 = 0usize;
    while y0 < rows.len() {
        let mut y1 = y0 + 1;
        while y1 < rows.len() && rows[y1] == rows[y0] {
            y1 += 1;
        }
        let x0 = rows[y0].0.max(clip_left);
        let x1 = w - rows[y0].1;
        if x1 > x0 {
            rects.push(XRectangle {
                x: x0 as i16,
                y: y0 as i16,
                width: (x1 - x0) as u16,
                height: (y1 - y0) as u16,
            });
        }
        y0 = y1;
    }
    if rects.is_empty() {
        // Nothing of the window is inside the clip: a one pixel shape far outside.
        rects.push(XRectangle {
            x: (w - 1) as i16,
            y: 0,
            width: 1,
            height: 1,
        });
    }
    rects
}
