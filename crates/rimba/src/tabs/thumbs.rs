//! The small pictures of pages in the Ctrl+Tab list. A page's picture is taken a moment after it
//! is shown or has loaded, when Ctrl+Tab starts, just before the command bar or the sliding sidebar
//! covers it, and when the tab is left. It is a copy of what the page's X window shows: a DevTools
//! capture would wake a page that is being hidden, and it stays awake. None are taken while the
//! list is set to Simple. Kept in memory only, for open tabs: a tab not opened since the start has none, and the list shows its icon.

use super::*;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

/// Twice the size in Switcher.svelte, for screens with a scale.
const W: usize = 340;
const H: usize = 212;
/// A page just shown or loaded gets this long to draw.
const SETTLE_MS: i64 = 700;
/// A page a panel was just taken off gets this long to draw what was under it.
const UNCOVERED: std::time::Duration = std::time::Duration::from_millis(250);

/// The pictures by tab: a number that grows with each new one, and the JPEG. Read by the scheme
/// handler on its own thread.
static PICTURES: Mutex<Option<HashMap<u32, (u32, Vec<u8>)>>> = Mutex::new(None);
static COUNT: AtomicU32 = AtomicU32::new(0);

fn pictures<R>(f: impl FnOnce(&mut HashMap<u32, (u32, Vec<u8>)>) -> R) -> R {
    let mut p = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
    f(p.get_or_insert_with(HashMap::new))
}

/// The JPEG behind `rimba://ui/_thumb/<tab>` (any thread).
pub fn picture(tab: &str) -> Option<Vec<u8>> {
    let tab: u32 = tab.parse().ok()?;
    pictures(|p| p.get(&tab).map(|x| x.1.clone()))
}

/// The address of tab `tab`'s picture for the list, or empty.
pub fn address(tab: u32) -> String {
    pictures(|p| p.get(&tab).map(|x| x.0))
        .map(|v| format!("rimba://ui/_thumb/{tab}?v={v}"))
        .unwrap_or_default()
}

pub fn forget(tab: u32) {
    pictures(|p| p.remove(&tab));
}

/// Take the shown pages' pictures once they have had time to draw.
pub fn soon() {
    let tabs = views::shown_tabs();
    crate::bridge::post_ui_delayed(SETTLE_MS, move || {
        if tabs == views::shown_tabs() {
            take_shown();
        }
    });
}

/// Take the shown pages' pictures now.
pub fn take_shown() {
    let (pages, area) = views::with_ui(|ui| views::shown_pages(ui));
    take(&pages, area);
}

/// Take the pictures of `pages` (tab and window), which are shown in `area`, unless a panel is
/// over them. The old ones stay until the new ones are there.
pub fn take(pages: &[(u32, u64)], area: (i32, i32, i32, i32)) {
    if !crate::settingsview::switcher_previews() || crate::panel::covers(area, UNCOVERED) {
        return;
    }
    for (tab, xid) in pages.iter().copied().filter(|p| p.1 != 0) {
        let started = Instant::now();
        let Some((px, w, h)) = crate::xsurface::picture(xid, W, H) else {
            continue;
        };
        let n = COUNT.fetch_add(1, Ordering::Relaxed) + 1;
        let copying = started.elapsed();
        std::thread::spawn(move || {
            let small = scale(&px, w, h);
            // CEF's image calls need the UI thread.
            crate::bridge::post_ui(move || {
                let started = Instant::now();
                let Some(jpeg) = small.and_then(|s| encode(&s)) else {
                    return;
                };
                if !with_tabs(|t| t.tab(tab).is_some()) {
                    return;
                }
                eprintln!(
                    "[thumbs] tab {tab}: {} bytes, copy {:.1} ms, encode {:.1} ms",
                    jpeg.len(),
                    copying.as_secs_f64() * 1000.0,
                    started.elapsed().as_secs_f64() * 1000.0
                );
                let newest = pictures(|p| {
                    let newest = p.get(&tab).is_none_or(|x| x.0 < n);
                    if newest {
                        p.insert(tab, (n, jpeg));
                    }
                    newest
                });
                if newest {
                    switcher::picture_ready(tab);
                }
            });
        });
    }
}

fn encode(px: &[u8]) -> Option<Vec<u8>> {
    let image = image_create()?;
    let (color, alpha) = (ColorType::BGRA_8888, AlphaType::OPAQUE);
    if image.add_bitmap(1.0, W as i32, H as i32, color, alpha, Some(px)) != 1 {
        return None;
    }
    let (mut w, mut h) = (0, 0);
    let data = image.as_jpeg(1.0, 82, Some(&mut w), Some(&mut h))?;
    let mut jpeg = vec![0u8; data.size()];
    data.data(Some(&mut jpeg), 0);
    (!jpeg.is_empty()).then_some(jpeg)
}

/// The part of a `w` x `h` page that a picture of `to_w` x `to_h` shows, from the top: its left
/// edge, width and height.
pub fn part(w: usize, h: usize, to_w: usize, to_h: usize) -> (usize, usize, usize) {
    let (cw, ch) = if w * to_h > h * to_w {
        ((h * to_w / to_h).max(1), h)
    } else {
        (w, (w * to_h / to_w).max(1))
    };
    ((w - cw) / 2, cw, ch)
}

/// `px` (4 bytes a pixel) as W x H: the part of that shape, each pixel the
/// mean of up to 4 x 4 of those it covers.
fn scale(px: &[u8], w: usize, h: usize) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || px.len() < w * h * 4 {
        return None;
    }
    let (left, cw, ch) = part(w, h, W, H);
    let mut out = Vec::with_capacity(W * H * 4);
    for y in 0..H {
        for x in 0..W {
            let mut sum = [0u32; 4];
            for j in 0..4 {
                let sy = (y * 4 + j) * ch / (H * 4);
                for i in 0..4 {
                    let sx = left + (x * 4 + i) * cw / (W * 4);
                    let at = (sy * w + sx) * 4;
                    for (s, p) in sum.iter_mut().zip(&px[at..at + 4]) {
                        *s += *p as u32;
                    }
                }
            }
            out.extend(sum.map(|s| (s / 16) as u8));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::{H, W, scale};

    #[test]
    fn a_picture_is_the_top_of_a_tall_page_and_the_middle_of_a_wide_one() {
        // Tall: the top is 10, the rest 200.
        let (w, h) = (400, 2000);
        let px: Vec<u8> = (0..w * h)
            .flat_map(|i| [if i / w < 260 { 10 } else { 200 }; 4])
            .collect();
        let out = scale(&px, w, h).unwrap();
        assert_eq!(out.len(), W * H * 4);
        assert!(out.iter().all(|p| *p == 10));
        // Wide: the outer quarters are 200, the middle 10.
        let (w, h) = (1000, 200);
        let px: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                [if (250..750).contains(&(i % w)) {
                    10
                } else {
                    200
                }; 4]
            })
            .collect();
        assert!(scale(&px, w, h).unwrap().iter().all(|p| *p == 10));
        // Smaller than the picture, and not enough bytes.
        assert_eq!(scale(&[7; 4], 1, 1).unwrap().len(), W * H * 4);
        assert!(scale(&[7; 8], 2, 2).is_none());
    }
}
