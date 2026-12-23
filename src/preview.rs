//! Decodes images and draws the before/after comparison on a worker thread.

use std::{
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, Sender, channel},
};

use image::{DynamicImage, ImageDecoder, ImageReader, Rgba, RgbaImage, imageops};
use ratatui::layout::Size;

use crate::graphics::{Driver, Picture};

/// Decoded images are shrunk to this side length to bound memory use.
const MAX_SIDE: u32 = 6000;
const MAX_DECODE_BYTES: u64 = 3 << 30;
pub const MAX_ZOOM: f64 = 16.0;

impl Default for View {
    fn default() -> Self {
        Self {
            area: Size::default(),
            zoom: 1.0,
            center: (0.5, 0.5),
            split: 0.5,
            side_by_side: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct View {
    /// Space available, in terminal cells.
    pub area: Size,
    pub zoom: f64,
    /// Centre of the visible part, 0..1.
    pub center: (f64, f64),
    /// Slider position, 0..1.
    pub split: f64,
    pub side_by_side: bool,
}

pub enum Request {
    Show {
        original: PathBuf,
        upscaled: Option<PathBuf>,
    },
    View(View),
    Clear,
}

pub struct Reply {
    /// The original image this belongs to, so late replies can be ignored.
    pub path: PathBuf,
    pub result: Result<(Picture, Size), String>,
}

/// `upright` applies EXIF rotation. The comparison leaves it off, to show the
/// pixels the engine works on.
pub fn spawn<T: Send + 'static>(
    driver: Driver,
    upright: bool,
    tx: Sender<T>,
    wrap: fn(Reply) -> T,
) -> Sender<Request> {
    let (req_tx, req_rx) = channel();
    std::thread::spawn(move || {
        worker(driver, upright, req_rx, |r| {
            let _ = tx.send(wrap(r));
        })
    });
    req_tx
}

fn worker(driver: Driver, upright: bool, rx: Receiver<Request>, reply: impl Fn(Reply)) {
    let mut original: Option<(PathBuf, RgbaImage)> = None;
    let mut upscaled: Option<RgbaImage> = None;
    let mut view: Option<View> = None;
    while let Ok(first) = rx.recv() {
        // Only the newest state matters; skip frames the user has already moved past.
        let mut show = None;
        for req in std::iter::once(first).chain(rx.try_iter()) {
            match req {
                Request::Show { original, upscaled } => show = Some((original, upscaled)),
                Request::View(v) => view = Some(v),
                Request::Clear => {
                    show = None;
                    original = None;
                    upscaled = None;
                }
            }
        }
        if let Some((orig_path, up_path)) = show {
            upscaled = None;
            if original.as_ref().is_none_or(|(p, _)| *p != orig_path) {
                original = None;
                match load(&orig_path, upright) {
                    Ok(img) => original = Some((orig_path, img)),
                    Err(e) => {
                        reply(Reply {
                            path: orig_path,
                            result: Err(e),
                        });
                        continue;
                    }
                }
            }
            if let Some(p) = up_path {
                match load(&p, upright) {
                    Ok(img) => upscaled = Some(img),
                    Err(e) => {
                        if let Some((path, _)) = &original {
                            reply(Reply {
                                path: path.clone(),
                                result: Err(e),
                            });
                        }
                        continue;
                    }
                }
            }
        }
        let (Some((path, orig)), Some(v)) = (&original, &view) else {
            continue;
        };
        if v.area.width < 2 || v.area.height < 1 {
            continue;
        }
        let (fw, fh) = driver.font_size();
        let canvas = (v.area.width as u32 * fw, v.area.height as u32 * fh);
        let frame = compose(orig, upscaled.as_ref(), v, canvas);
        let size = Size::new(
            (frame.width().div_ceil(fw) as u16).min(v.area.width),
            (frame.height().div_ceil(fh) as u16).min(v.area.height),
        );
        let result = driver.encode(frame, size).map(|p| (p, size));
        reply(Reply {
            path: path.clone(),
            result,
        });
    }
}

fn load(path: &Path, upright: bool) -> Result<RgbaImage, String> {
    let decode = || -> image::ImageResult<DynamicImage> {
        let mut reader = ImageReader::open(path)?.with_guessed_format()?;
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(MAX_DECODE_BYTES);
        reader.limits(limits);
        let mut decoder = reader.into_decoder()?;
        let orientation = decoder.orientation();
        let mut img = DynamicImage::from_decoder(decoder)?;
        if upright && let Ok(o) = orientation {
            img.apply_orientation(o);
        }
        Ok(img)
    };
    let img = decode().map_err(|e| format!("No preview for {}: {e}", path.display()))?;
    let img = if img.width().max(img.height()) > MAX_SIDE {
        img.thumbnail(MAX_SIDE, MAX_SIDE)
    } else {
        img
    };
    Ok(img.into_rgba8())
}

/// The visible part of an image, as fractions of its size: (x, y, width, height).
fn visible(
    (w, h): (u32, u32),
    canvas: (u32, u32),
    zoom: f64,
    center: (f64, f64),
) -> ((f64, f64, f64, f64), (u32, u32)) {
    let (w, h) = (w as f64, h as f64);
    let (cw, ch) = (canvas.0 as f64, canvas.1 as f64);
    let scale = (cw / w).min(ch / h) * zoom;
    let (dw, dh) = (w * scale, h * scale);
    let (fw, fh) = ((cw / dw).min(1.0), (ch / dh).min(1.0));
    let x = (center.0 - fw / 2.0).clamp(0.0, 1.0 - fw);
    let y = (center.1 - fh / 2.0).clamp(0.0, 1.0 - fh);
    let size = (
        (dw.min(cw).round() as u32).max(1),
        (dh.min(ch).round() as u32).max(1),
    );
    ((x, y, fw, fh), size)
}

fn cut(img: &RgbaImage, (x, y, w, h): (f64, f64, f64, f64), size: (u32, u32)) -> RgbaImage {
    let (iw, ih) = (img.width() as f64, img.height() as f64);
    let px = ((x * iw) as u32).min(img.width() - 1);
    let py = ((y * ih) as u32).min(img.height() - 1);
    let pw = ((w * iw).round() as u32).clamp(1, img.width() - px);
    let ph = ((h * ih).round() as u32).clamp(1, img.height() - py);
    let view = imageops::crop_imm(img, px, py, pw, ph);
    imageops::resize(&*view, size.0, size.1, imageops::FilterType::Triangle)
}

fn compose(orig: &RgbaImage, up: Option<&RgbaImage>, v: &View, canvas: (u32, u32)) -> RgbaImage {
    let dims = orig.dimensions();
    let Some(up) = up else {
        let (part, size) = visible(dims, canvas, v.zoom, v.center);
        return cut(orig, part, size);
    };
    if v.side_by_side {
        let gap = (canvas.0 / 100).max(2);
        let half = ((canvas.0.saturating_sub(gap)) / 2).max(1);
        let (part, size) = visible(dims, (half, canvas.1), v.zoom, v.center);
        let mut out = RgbaImage::new(size.0 * 2 + gap, size.1);
        imageops::replace(&mut out, &cut(orig, part, size), 0, 0);
        imageops::replace(&mut out, &cut(up, part, size), (size.0 + gap) as i64, 0);
        return out;
    }
    let (part, size) = visible(dims, canvas, v.zoom, v.center);
    let mut out = cut(up, part, size);
    let before = cut(orig, part, size);
    let split = (v.split.clamp(0.0, 1.0) * size.0 as f64) as u32;
    if split > 0 {
        let left = imageops::crop_imm(&before, 0, 0, split.min(size.0), size.1);
        imageops::replace(&mut out, &*left, 0, 0);
    }
    let bar = (size.0 / 300).max(1);
    for x in split.saturating_sub(bar)..(split + bar).min(size.0) {
        for y in 0..size.1 {
            out.put_pixel(x, y, Rgba([255, 255, 255, 255]));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, c: [u8; 4]) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba(c))
    }

    fn view(side_by_side: bool, split: f64, zoom: f64) -> View {
        View {
            area: Size::new(1, 1),
            zoom,
            center: (0.5, 0.5),
            split,
            side_by_side,
        }
    }

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];

    #[test]
    fn slider_shows_original_left_and_result_right() {
        let (a, b) = (solid(100, 50, RED), solid(400, 200, BLUE));
        let out = compose(&a, Some(&b), &view(false, 0.5, 1.0), (200, 200));
        assert_eq!(out.dimensions(), (200, 100));
        assert_eq!(out.get_pixel(10, 50).0, RED);
        assert_eq!(out.get_pixel(190, 50).0, BLUE);
        // Both extremes must stay in bounds.
        for split in [0.0, 1.0] {
            compose(&a, Some(&b), &view(false, split, 1.0), (200, 200));
        }
    }

    #[test]
    fn side_by_side_fits_the_canvas() {
        let (a, b) = (solid(100, 50, RED), solid(400, 200, BLUE));
        let out = compose(&a, Some(&b), &view(true, 0.5, 1.0), (200, 200));
        assert!(out.width() <= 200);
        assert_eq!(out.get_pixel(5, 5).0, RED);
        assert_eq!(out.get_pixel(out.width() - 5, 5).0, BLUE);
    }

    #[test]
    fn zoom_shows_a_smaller_part_and_stays_inside() {
        let ((x, y, w, h), size) = visible((100, 100), (200, 200), 4.0, (1.0, 0.0));
        assert_eq!((w, h), (0.25, 0.25));
        assert_eq!((x, y), (0.75, 0.0));
        assert_eq!(size, (200, 200));
    }
}
