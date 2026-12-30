use image::codecs::jpeg::JpegEncoder;
use image::{ExtendedColorType, ImageFormat};

/// Tile edge length in pixels for dirty-region scanning.
const TILE_SIZE: u32 = 32;
/// Per-channel RGB difference threshold to ignore JPEG compression ringing noise.
const PIXEL_DIFF_THRESHOLD: u8 = 8;
/// Pixel sampling stride inside each tile during dirty detection (2 => 4x faster scan).
const SCAN_STRIDE: u32 = 2;
/// Fallback to full keyframe when the dirty bounding rect exceeds this share of viewport area.
const MAX_PATCH_AREA_RATIO: f64 = 0.45;
/// Force a full keyframe after this many consecutive patches to prevent cumulative JPEG drift.
const MAX_DELTAS_BEFORE_KEYFRAME: u32 = 60;
/// JPEG quality for cropped dirty-region patches (crisp text, hover states, and captcha sliders).
const PATCH_JPEG_QUALITY: u8 = 78;
/// Only emit a patch if its encoded byte size is strictly smaller than this % of the full JPEG.
const MAX_PATCH_BYTE_RATIO_PCT: usize = 85;

/// Output of comparing an incoming screencast JPEG against the last transmitted frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EncodedBrowserFrame {
    /// Identical frame (no tile exceeded the pixel diff threshold); skip transmission.
    Unchanged,
    /// Full keyframe (original CDP JPEG forwarded without re-encoding).
    Keyframe {
        full_width: u32,
        full_height: u32,
        jpeg: Vec<u8>,
    },
    /// Incremental dirty-region patch (cropped JPEG covering `[x..x+w, y..y+h]`).
    Patch {
        full_width: u32,
        full_height: u32,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        jpeg: Vec<u8>,
        raw_full_bytes: usize,
    },
}

/// Stateful per-subscriber dirty-rect encoder for AI browser screencast frames.
///
/// Only feed frames that will actually be transmitted on the reliable QUIC stream so
/// `prev_rgb` stays strictly synchronized with the client's composited framebuffer.
#[derive(Default)]
pub struct BrowserDeltaEncoder {
    prev_rgb: Vec<u8>,
    prev_width: u32,
    prev_height: u32,
    deltas_since_keyframe: u32,
    refine: std::collections::VecDeque<(u32, u32, u32, u32)>,
}

impl BrowserDeltaEncoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Resets reference state (e.g., when a page becomes inactive) so the next frame is a keyframe.
    pub fn reset(&mut self) {
        self.refine.clear();
        self.prev_rgb.clear();
        self.prev_width = 0;
        self.prev_height = 0;
        self.deltas_since_keyframe = 0;
    }

    /// Keep the full source as the reference even when the reliable preview
    /// is downsampled. Restore its detail one small tile at a time when idle.
    pub fn encode_budgeted(
        &mut self,
        raw: Vec<u8>,
        w: u32,
        h: u32,
        bytes: usize,
    ) -> EncodedBrowserFrame {
        let mut result = self.encode(raw, w, h);
        let (jpeg, rect) = match &mut result {
            EncodedBrowserFrame::Unchanged => return result,
            EncodedBrowserFrame::Keyframe {
                jpeg,
                full_width,
                full_height,
            } => {
                self.refine.clear();
                (jpeg, (0, 0, *full_width, *full_height))
            }
            EncodedBrowserFrame::Patch {
                jpeg, x, y, w, h, ..
            } => (jpeg, (*x, *y, *w, *h)),
        };
        if jpeg.len() > bytes && !self.prev_rgb.is_empty() {
            if let Ok(image) = image::load_from_memory_with_format(jpeg, ImageFormat::Jpeg) {
                let rgb = image.into_rgb8();
                let enforce_floor = rgb.width() >= 480;
                if let Some(preview) = crate::browser_interaction::fit_jpeg_with_floor(
                    &rgb,
                    bytes,
                    68,
                    if enforce_floor { 0.65 } else { 0.0 },
                    enforce_floor,
                ) {
                    *jpeg = preview;
                    // A newer full preview covers all older work. Repeated large
                    // patches can be refined together from the latest reference.
                    if self.refine.len() >= 16 {
                        self.refine.clear();
                        self.refine
                            .push_back((0, 0, self.prev_width, self.prev_height));
                    } else {
                        self.refine.push_back(rect);
                    }
                }
            }
        }
        result
    }

    pub fn needs_refinement(&self) -> bool {
        !self.refine.is_empty()
    }

    /// A datagram may show an intermediate position that has already returned
    /// to the reliable baseline. Advance the reliable sequence even if there
    /// is no dirty rectangle, so the client can retire that overlay.
    pub fn confirm_unchanged(&mut self) -> Option<EncodedBrowserFrame> {
        if self.prev_rgb.is_empty() {
            return None;
        }
        self.refine.push_front((
            0,
            0,
            self.prev_width.min(TILE_SIZE),
            self.prev_height.min(TILE_SIZE),
        ));
        self.next_refinement(4096)
    }

    pub fn next_refinement(&mut self, limit: usize) -> Option<EncodedBrowserFrame> {
        while let Some((x, y, w, h)) = self.refine.pop_front() {
            let area_limit = limit.saturating_mul(16);
            if w as usize * h as usize <= area_limit || (w <= 32 && h <= 32) {
                let jpeg = encode_rgb_patch(&self.prev_rgb, self.prev_width, x, y, w, h).ok()?;
                if jpeg.len() <= limit || (w <= 32 && h <= 32) {
                    return Some(EncodedBrowserFrame::Patch {
                        full_width: self.prev_width,
                        full_height: self.prev_height,
                        x,
                        y,
                        w,
                        h,
                        jpeg,
                        raw_full_bytes: 0,
                    });
                }
            }
            if w > h {
                self.refine.push_back((x, y, w / 2, h));
                self.refine.push_back((x + w / 2, y, w - w / 2, h));
            } else {
                self.refine.push_back((x, y, w, h / 2));
                self.refine.push_back((x, y + h / 2, w, h - h / 2));
            }
        }
        None
    }

    /// Compares `full_jpeg` against the previously sent frame and returns either
    /// `Unchanged`, `Patch` (small dirty rect), or `Keyframe` (original full JPEG).
    pub fn encode(
        &mut self,
        full_jpeg: Vec<u8>,
        fallback_width: u32,
        fallback_height: u32,
    ) -> EncodedBrowserFrame {
        let decoded = match image::load_from_memory_with_format(&full_jpeg, ImageFormat::Jpeg) {
            Ok(img) => img.to_rgb8(),
            Err(_) => {
                self.reset();
                return EncodedBrowserFrame::Keyframe {
                    full_width: fallback_width,
                    full_height: fallback_height,
                    jpeg: full_jpeg,
                };
            }
        };

        let width = decoded.width();
        let height = decoded.height();
        let curr_rgb = decoded.into_raw();
        let expected_len = (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(3);
        if width == 0 || height == 0 || curr_rgb.len() != expected_len {
            self.reset();
            return EncodedBrowserFrame::Keyframe {
                full_width: fallback_width,
                full_height: fallback_height,
                jpeg: full_jpeg,
            };
        }

        let need_keyframe = self.prev_rgb.is_empty()
            || self.prev_width != width
            || self.prev_height != height
            || self.deltas_since_keyframe >= MAX_DELTAS_BEFORE_KEYFRAME;

        if need_keyframe {
            self.prev_rgb = curr_rgb;
            self.prev_width = width;
            self.prev_height = height;
            self.deltas_since_keyframe = 0;
            return EncodedBrowserFrame::Keyframe {
                full_width: width,
                full_height: height,
                jpeg: full_jpeg,
            };
        }

        let Some((rx, ry, rw, rh)) = find_dirty_rect(&self.prev_rgb, &curr_rgb, width, height)
        else {
            return EncodedBrowserFrame::Unchanged;
        };

        let total_area = (width as u64).saturating_mul(height as u64);
        let dirty_area = (rw as u64).saturating_mul(rh as u64);
        let area_ratio = if total_area > 0 {
            (dirty_area as f64) / (total_area as f64)
        } else {
            1.0
        };

        if area_ratio > MAX_PATCH_AREA_RATIO {
            self.prev_rgb = curr_rgb;
            self.deltas_since_keyframe = 0;
            return EncodedBrowserFrame::Keyframe {
                full_width: width,
                full_height: height,
                jpeg: full_jpeg,
            };
        }

        let raw_full_bytes = full_jpeg.len();
        let patch_jpeg = match encode_rgb_patch(&curr_rgb, width, rx, ry, rw, rh) {
            Ok(bytes) => bytes,
            Err(_) => {
                self.prev_rgb = curr_rgb;
                self.deltas_since_keyframe = 0;
                return EncodedBrowserFrame::Keyframe {
                    full_width: width,
                    full_height: height,
                    jpeg: full_jpeg,
                };
            }
        };

        // Only send as patch if it meaningfully saves bandwidth over the full JPEG.
        if patch_jpeg.is_empty()
            || patch_jpeg.len().saturating_mul(100)
                >= raw_full_bytes.saturating_mul(MAX_PATCH_BYTE_RATIO_PCT)
        {
            self.prev_rgb = curr_rgb;
            self.deltas_since_keyframe = 0;
            return EncodedBrowserFrame::Keyframe {
                full_width: width,
                full_height: height,
                jpeg: full_jpeg,
            };
        }

        self.prev_rgb = curr_rgb;
        self.deltas_since_keyframe = self.deltas_since_keyframe.saturating_add(1);
        EncodedBrowserFrame::Patch {
            full_width: width,
            full_height: height,
            x: rx,
            y: ry,
            w: rw,
            h: rh,
            jpeg: patch_jpeg,
            raw_full_bytes,
        }
    }
}

/// Scans `prev` and `curr` RGB24 buffers in 32x32 tiles and returns an 8px-aligned
/// dirty bounding rectangle `(x, y, w, h)`, or `None` if no tile changed.
fn find_dirty_rect(prev: &[u8], curr: &[u8], width: u32, height: u32) -> Option<(u32, u32, u32, u32)> {
    let tiles_x = width.div_ceil(TILE_SIZE);
    let tiles_y = height.div_ceil(TILE_SIZE);
    let row_stride = (width as usize).saturating_mul(3);

    let mut min_tx = u32::MAX;
    let mut min_ty = u32::MAX;
    let mut max_tx = 0u32;
    let mut max_ty = 0u32;
    let mut any_dirty = false;

    for ty in 0..tiles_y {
        let y0 = ty.saturating_mul(TILE_SIZE);
        let y1 = (y0 + TILE_SIZE).min(height);
        for tx in 0..tiles_x {
            let x0 = tx.saturating_mul(TILE_SIZE);
            let x1 = (x0 + TILE_SIZE).min(width);
            if tile_is_dirty(prev, curr, row_stride, x0, y0, x1, y1) {
                any_dirty = true;
                min_tx = min_tx.min(tx);
                min_ty = min_ty.min(ty);
                max_tx = max_tx.max(tx);
                max_ty = max_ty.max(ty);
            }
        }
    }

    if !any_dirty {
        return None;
    }

    // Align dirty rect to 8px boundaries (JPEG MCU alignment) with 8px safety padding.
    let pad = 8u32;
    let x0 = min_tx.saturating_mul(TILE_SIZE).saturating_sub(pad) & !7;
    let y0 = min_ty.saturating_mul(TILE_SIZE).saturating_sub(pad) & !7;
    let x1 = (((max_tx + 1).saturating_mul(TILE_SIZE).saturating_add(pad) + 7) & !7).min(width);
    let y1 = (((max_ty + 1).saturating_mul(TILE_SIZE).saturating_add(pad) + 7) & !7).min(height);
    let w = x1.saturating_sub(x0);
    let h = y1.saturating_sub(y0);
    if w == 0 || h == 0 {
        return None;
    }
    Some((x0, y0, w, h))
}

fn tile_is_dirty(
    prev: &[u8],
    curr: &[u8],
    row_stride: usize,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
) -> bool {
    let mut y = y0;
    while y < y1 {
        let row_off = (y as usize).saturating_mul(row_stride);
        let mut x = x0;
        while x < x1 {
            let idx = row_off + (x as usize).saturating_mul(3);
            if idx + 2 < prev.len()
                && idx + 2 < curr.len()
                && (prev[idx].abs_diff(curr[idx]) > PIXEL_DIFF_THRESHOLD
                    || prev[idx + 1].abs_diff(curr[idx + 1]) > PIXEL_DIFF_THRESHOLD
                    || prev[idx + 2].abs_diff(curr[idx + 2]) > PIXEL_DIFF_THRESHOLD)
            {
                return true;
            }
            x += SCAN_STRIDE;
        }
        y += SCAN_STRIDE;
    }
    false
}

fn encode_rgb_patch(
    full_rgb: &[u8],
    full_width: u32,
    rx: u32,
    ry: u32,
    rw: u32,
    rh: u32,
) -> Result<Vec<u8>, image::ImageError> {
    let full_row = (full_width as usize).saturating_mul(3);
    let patch_row = (rw as usize).saturating_mul(3);
    let mut crop = vec![0u8; patch_row.saturating_mul(rh as usize)];
    for row in 0..(rh as usize) {
        let src_start = ((ry as usize) + row)
            .saturating_mul(full_row)
            .saturating_add((rx as usize).saturating_mul(3));
        let src_end = src_start.saturating_add(patch_row);
        let dst_start = row.saturating_mul(patch_row);
        let dst_end = dst_start.saturating_add(patch_row);
        if src_end <= full_rgb.len() && dst_end <= crop.len() {
            crop[dst_start..dst_end].copy_from_slice(&full_rgb[src_start..src_end]);
        }
    }

    let mut out = Vec::with_capacity((rw as usize).saturating_mul(rh as usize) / 4);
    let mut encoder = JpegEncoder::new_with_quality(&mut out, PATCH_JPEG_QUALITY);
    encoder.encode(&crop, rw, rh, ExtendedColorType::Rgb8)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_solid_jpeg(width: u32, height: u32, bg: [u8; 3], rect: Option<(u32, u32, u32, u32, [u8; 3])>) -> anyhow::Result<Vec<u8>> {
        let mut rgb = vec![0u8; (width as usize) * (height as usize) * 3];
        for y in 0..height {
            for x in 0..width {
                let mut color = bg;
                // Add mild deterministic gradient so full JPEG is realistic in size.
                color[0] = color[0].wrapping_add(((x / 8) % 32) as u8);
                color[1] = color[1].wrapping_add(((y / 8) % 32) as u8);
                if let Some((rx, ry, rw, rh, c)) = rect {
                    if x >= rx && x < rx + rw && y >= ry && y < ry + rh {
                        color = c;
                    }
                }
                let idx = ((y as usize) * (width as usize) + (x as usize)) * 3;
                rgb[idx] = color[0];
                rgb[idx + 1] = color[1];
                rgb[idx + 2] = color[2];
            }
        }
        let mut out = Vec::new();
        let mut enc = JpegEncoder::new_with_quality(&mut out, 65);
        enc.encode(&rgb, width, height, ExtendedColorType::Rgb8)?;
        Ok(out)
    }

    #[test]
    fn delta_encoder_emits_keyframe_then_unchanged_then_small_patch() -> anyhow::Result<()> {
        let mut encoder = BrowserDeltaEncoder::new();
        let base = make_solid_jpeg(640, 480, [40, 50, 60], None)?;
        let base_len = base.len();

        // 1. First frame is always a Keyframe.
        let first = encoder.encode(base.clone(), 640, 480);
        assert!(matches!(first, EncodedBrowserFrame::Keyframe { full_width: 640, full_height: 480, .. }));

        // 2. Identical second frame is skipped as Unchanged.
        let same = encoder.encode(base, 640, 480);
        assert_eq!(same, EncodedBrowserFrame::Unchanged);

        // 3. Small slider movement produces a tight Patch smaller than the full JPEG.
        let moved = make_solid_jpeg(640, 480, [40, 50, 60], Some((100, 200, 60, 40, [240, 20, 20])))?;
        let patch = encoder.encode(moved, 640, 480);
        match patch {
            EncodedBrowserFrame::Patch { full_width, full_height, x, y, w, h, jpeg, .. } => {
                assert_eq!((full_width, full_height), (640, 480));
                assert!(x <= 100 && x + w >= 160);
                assert!(y <= 200 && y + h >= 240);
                assert!(w < 200 && h < 160, "expected compact patch, got {w}x{h}");
                assert!(jpeg.len() < base_len, "expected patch ({}) < base ({base_len})", jpeg.len());
            }
            other => anyhow::bail!("expected Patch, got {other:?}"),
        }

        // 4. Full-viewport change falls back to Keyframe.
        let full_change = make_solid_jpeg(640, 480, [200, 180, 30], None)?;
        let keyframe = encoder.encode(full_change, 640, 480);
        assert!(matches!(keyframe, EncodedBrowserFrame::Keyframe { .. }));

        // 5. Dimension change forces a Keyframe.
        let resized = make_solid_jpeg(320, 240, [200, 180, 30], None)?;
        let resized_frame = encoder.encode(resized, 320, 240);
        assert!(matches!(
            resized_frame,
            EncodedBrowserFrame::Keyframe { full_width: 320, full_height: 240, .. }
        ));
        Ok(())
    }
}
