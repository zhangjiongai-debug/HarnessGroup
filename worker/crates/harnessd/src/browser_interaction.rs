//! Latency-sensitive browser delivery. Only the reliable stream advances the delta
//! reference. Each datagram is a replaceable, absolute image of the current drag.
use harness_proto::harness::v1::{
    BrowserController, BrowserInputEvent, BrowserInputKind, BrowserPageState,
};
use image::{codecs::jpeg::JpegEncoder, imageops, ExtendedColorType, RgbImage};
use std::time::Duration;

pub const MAX_REGION: usize = 1200;
pub const REGION_HEADER: usize = 16 + 41; // subscription, scene, then the type-4 payload header
pub const SCENE_START: u8 = 2;
pub const REGION: u8 = 4;

#[derive(Clone, Copy, Default, Debug)]
pub struct Drag {
    pub start: (f64, f64),
    pub point: (f64, f64),
    pub pressed: bool,
}

impl Drag {
    pub fn update(&mut self, input: &BrowserInputEvent) {
        match input.kind() {
            BrowserInputKind::MousePressed => {
                self.start = (input.x, input.y);
                self.point = self.start;
                self.pressed = true;
            }
            BrowserInputKind::MouseMoved if self.pressed => self.point = (input.x, input.y),
            BrowserInputKind::MouseReleased | BrowserInputKind::Close => self.pressed = false,
            _ => {}
        }
    }
}

pub fn interactive(state: &BrowserPageState) -> bool {
    state.controller == BrowserController::User as i32
        || state.login_page
        || !state.handoff_reason.is_empty()
        || state.payment_prompt_pending
}

pub fn scene_changed(a: &BrowserPageState, b: &BrowserPageState) -> bool {
    a.active != b.active
        || a.url != b.url
        || a.viewport_width != b.viewport_width
        || a.viewport_height != b.viewport_height
}

#[derive(Clone, Copy, Debug)]
pub struct Budget {
    pub bytes: usize,
    pub window: usize,
}

impl Budget {
    pub fn new(rtt: Duration, cwnd: u64, lossy: bool, takeover: bool, dragging: bool) -> Self {
        let weak = lossy || rtt >= Duration::from_millis(200) || cwnd < 10_000;
        // Bound unsupersedable in-flight data without starving 70%-scaled (896x602) frames
        // down into unreadable 4-6 KB mosaic thumbnails on cross-NAT links.
        let bytes = if weak {
            (cwnd.saturating_mul(220) / (rtt.as_millis() as u64).max(40)).clamp(16_384, 49_152)
                as usize
        } else if takeover {
            72 * 1024
        } else {
            usize::MAX
        };
        Self {
            bytes: if dragging { bytes.min(28 * 1024) } else { bytes },
            window: (cwnd as usize).clamp(12_288, 32_768),
        }
    }

    pub fn can_send(self, count: usize, outstanding: usize, largest: usize) -> bool {
        count == 0 || (count < 4 && largest <= 8192 && outstanding + 2048 <= self.window)
    }

    /// Restrict a pipelined frame to the unused part of the small-frame window,
    /// keeping an 8 KB floor so pipelining never forces severe mosaic downsampling.
    pub fn frame_limit(self, outstanding: usize, recent_limit: Option<usize>) -> usize {
        let limit = self.bytes.min(recent_limit.unwrap_or(usize::MAX));
        if outstanding == 0 {
            limit
        } else {
            limit.min(self.window.saturating_sub(outstanding).max(8192))
        }
    }

    pub fn slow_release(bytes: usize, hold: Duration) -> Option<usize> {
        // Tiny frames mainly measure the RTT. Use larger transfers to estimate
        // the payload that could be delivered promptly while preserving readability.
        if bytes < 8192 || hold < Duration::from_millis(500) {
            return None;
        }
        Some((bytes.saturating_mul(220) / hold.as_millis() as usize).clamp(16_384, 49_152))
    }
}

/// Keep the original destination coordinates. The client scales this JPEG into
/// that rectangle, so no viewport or input mapping changes during adaptation.
pub fn fit_jpeg(rgb: &RgbImage, budget: usize, quality: u8) -> Option<Vec<u8>> {
    fit_jpeg_with_floor(rgb, budget, quality, 0.0, false)
}

/// Fits a browser frame to `budget` while enforcing `min_scale` on large canvases so text
/// and captcha pieces never collapse into an unreadable low-res mosaic.
pub fn fit_jpeg_with_floor(
    rgb: &RgbImage,
    budget: usize,
    quality: u8,
    min_scale: f64,
    allow_floor_overflow: bool,
) -> Option<Vec<u8>> {
    let (w, h) = rgb.dimensions();
    if w == 0 || h == 0 || budget < 700 {
        return None;
    }
    let pixels = (w as f64) * (h as f64);
    let floor = min_scale.clamp(0.0, 1.0);
    let mut scale = (((budget - 600) as f64 * 20.0) / pixels)
        .sqrt()
        .clamp(floor, 1.0);
    let mut last_encoded = None;
    for attempt in 0..5 {
        let width = ((w as f64 * scale).round() as u32).max(1);
        let height = ((h as f64 * scale).round() as u32).max(1);
        let shrunk;
        let src = if (width, height) == (w, h) {
            rgb
        } else {
            shrunk = imageops::thumbnail(rgb, width, height);
            &shrunk
        };
        let mut out = Vec::new();
        let min_q = if floor > 0.0 { 46 } else { 32 };
        JpegEncoder::new_with_quality(&mut out, quality.saturating_sub(attempt * 5).max(min_q))
            .encode(src, width, height, ExtendedColorType::Rgb8)
            .ok()?;
        if out.len() <= budget {
            return Some(out);
        }
        last_encoded = Some(out.clone());
        let next = scale
            * (0.92 * ((budget - 600) as f64 / (out.len() - 600).max(1) as f64).sqrt()).min(0.82);
        if floor > 0.0 && scale <= floor + 1e-4 {
            break;
        }
        scale = next.max(floor);
    }
    if allow_floor_overflow {
        last_encoded
    } else {
        None
    }
}

pub fn region_packet(
    jpeg: &[u8],
    viewport: (f64, f64),
    drag: Drag,
    subscription: u64,
    scene: u64,
    seq: u64,
    timestamp: i64,
    limit: usize,
) -> Option<Vec<u8>> {
    if scene == 0 || !drag.pressed || viewport.0 <= 0.0 || viewport.1 <= 0.0 {
        return None;
    }
    let frame = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg).ok()?;
    let (w, h) = (frame.width(), frame.height());
    // Focus the single-MTU datagram preview tightly around the active pointer tip
    // (extending slightly toward drag.start on short drags) so the cropped patch stays
    // near 1:1 resolution at crisp JPEG quality instead of smearing long slider drags.
    fn axis(start: f64, point: f64, css: f64, n: u32, trail: f64, pad: f64) -> (u32, u32) {
        let scale = n as f64 / css;
        let anchor = start.clamp(point - trail, point + trail);
        let lo = ((anchor.min(point) - pad) * scale).floor().clamp(0.0, n as f64) as u32;
        let hi = ((anchor.max(point) + pad) * scale).ceil().clamp(0.0, n as f64) as u32;
        (lo, hi.saturating_sub(lo))
    }
    let (x, rw) = axis(drag.start.0, drag.point.0, viewport.0, w, 44.0, 72.0);
    let (y, rh) = axis(drag.start.1, drag.point.1, viewport.1, h, 28.0, 44.0);
    if rw == 0 || rh == 0 {
        return None;
    }
    let crop = frame.crop_imm(x, y, rw, rh).into_rgb8();
    let small = fit_jpeg(&crop, limit.min(MAX_REGION).checked_sub(REGION_HEADER)?, 72)?;
    let mut packet = Vec::with_capacity(REGION_HEADER + small.len());
    for v in [subscription, scene, seq, timestamp.max(0) as u64] {
        packet.extend(v.to_be_bytes());
    }
    for v in [w, h, x, y, rw, rh] {
        packet.extend(v.to_be_bytes());
    }
    packet.push(REGION);
    packet.extend(small);
    Some(packet)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser_delta::{BrowserDeltaEncoder, EncodedBrowserFrame};

    fn noisy_frame() -> Vec<u8> {
        let rgb: Vec<u8> = (0..320 * 160 * 3u32)
            .map(|v| ((v.wrapping_mul(2654435761) >> 21) ^ v) as u8)
            .collect();
        let mut out = Vec::new();
        JpegEncoder::new_with_quality(&mut out, 86)
            .encode(&rgb, 320, 160, ExtendedColorType::Rgb8)
            .unwrap();
        out
    }

    #[test]
    fn limit_weak_links_before_handoff_and_pipeline_small_frames() {
        let budget = Budget::new(Duration::from_millis(220), 3150, true, false, false);
        assert_eq!(budget.bytes, 16_384);
        assert!(budget.can_send(1, 2000, 2000));
        assert!(!budget.can_send(3, 11_000, 2000));
        assert!(!budget.can_send(1, 29_980, 29_980));
        let healthy = Budget::new(Duration::from_millis(80), 32_000, false, false, false);
        assert_eq!(healthy.bytes, usize::MAX);
        assert!(healthy.can_send(3, 9_000, 3_000));
        assert!(!healthy.can_send(4, 4_000, 1_000));
        let limit = Budget::slow_release(29_980, Duration::from_millis(3200));
        assert_eq!(healthy.frame_limit(0, limit), 16_384);
        assert_eq!(healthy.frame_limit(5400, None), 32_000 - 5400);
        assert_eq!(Budget::slow_release(1024, Duration::from_secs(1)), None);
    }

    #[test]
    fn preview_preserves_coordinates_and_detail_covers_canvas() {
        let mut encoder = BrowserDeltaEncoder::new();
        let src = noisy_frame();
        assert!(src.len() > 4096);
        let preview = encoder.encode_budgeted(src.clone(), 320, 160, 4096);
        let EncodedBrowserFrame::Keyframe {
            full_width,
            full_height,
            jpeg,
        } = preview
        else {
            panic!("expected preview")
        };
        assert_eq!((full_width, full_height), (320, 160));
        assert!(jpeg.len() <= 4096);
        assert!(image::load_from_memory(&jpeg).unwrap().width() < 320);
        let mut area = 0;
        while let Some(EncodedBrowserFrame::Patch {
            x, y, w, h, jpeg, ..
        }) = encoder.next_refinement(4096)
        {
            assert!(x + w <= 320 && y + h <= 160 && jpeg.len() <= 4096);
            area += w * h;
        }
        assert_eq!(area, 320 * 160);
        assert!(!encoder.needs_refinement());
        assert_eq!(
            encoder.encode_budgeted(src.clone(), 320, 160, 4096),
            EncodedBrowserFrame::Unchanged
        );
        assert!(matches!(
            encoder.confirm_unchanged(),
            Some(EncodedBrowserFrame::Patch { w: 32, h: 32, .. })
        ));
        encoder.reset();
        assert!(encoder.confirm_unchanged().is_none());
        encoder.encode_budgeted(src, 320, 160, 4096);
        assert!(encoder.needs_refinement());
        encoder.reset();
        assert!(!encoder.needs_refinement());
    }

    #[test]
    fn independent_region_fits_mtu_clamps_and_preserves_css_coordinates() {
        let jpeg = noisy_frame();
        let drag = Drag {
            pressed: true,
            start: (40., 100.),
            point: (620., 250.),
        };
        let packet = region_packet(&jpeg, (640., 320.), drag, 15, 42, 73, 1234, 1170).unwrap();
        assert!(packet.len() <= 1170);
        assert_eq!(packet[56], REGION);
        for (i, v) in [15u64, 42, 73, 1234].iter().enumerate() {
            assert_eq!(&packet[i * 8..i * 8 + 8], &v.to_be_bytes());
        }
        for (i, v) in [320u32, 160, 252, 89, 68, 58].iter().enumerate() {
            assert_eq!(&packet[32 + i * 4..36 + i * 4], &v.to_be_bytes());
        }
        assert!(image::load_from_memory(&packet[REGION_HEADER..]).is_ok());
        assert!(
            region_packet(&jpeg, (640., 320.), Drag::default(), 15, 42, 73, 1234, 1170).is_none()
        );
        assert!(region_packet(&jpeg, (640., 320.), drag, 15, 42, 73, 1234, 600).is_none());
    }
}
