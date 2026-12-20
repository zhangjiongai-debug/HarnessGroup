use std::io::Read;
use std::path::Path;
use std::process::Command;

use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use harness_proto::harness::v1::ImageRef;
use uuid::Uuid;

pub const MAX_IMAGE_EDGE: u32 = 1568;
pub const MAX_IMAGE_OUTPUT_BYTES: usize = 5 * 1024 * 1024;
pub const MAX_IMAGE_RAW_BYTES: usize = 50 * 1024 * 1024;

const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "heic", "heif", "tiff", "tif", "bmp",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Webp,
    Gif,
    Heic,
    Tiff,
    Bmp,
}

impl ImageFormat {
    pub fn mime_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
            Self::Gif => "image/gif",
            Self::Heic => "image/heic",
            Self::Tiff => "image/tiff",
            Self::Bmp => "image/bmp",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
            Self::Gif => "gif",
            Self::Heic => "heic",
            Self::Tiff => "tiff",
            Self::Bmp => "bmp",
        }
    }
}

pub fn is_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| IMAGE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

pub fn detect_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.len() >= 8 && bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(ImageFormat::Png);
    }
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Some(ImageFormat::Jpeg);
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(ImageFormat::Webp);
    }
    if bytes.len() >= 6 && (&bytes[0..6] == b"GIF87a" || &bytes[0..6] == b"GIF89a") {
        return Some(ImageFormat::Gif);
    }
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        let brand = &bytes[8..12];
        if matches!(
            brand,
            b"heic" | b"heix" | b"hevc" | b"hevx" | b"heim" | b"heis" | b"mif1" | b"msf1" | b"avif"
        ) {
            return Some(ImageFormat::Heic);
        }
    }
    if bytes.len() >= 4
        && (&bytes[0..4] == b"II*\x00" || &bytes[0..4] == b"MM\x00*")
    {
        return Some(ImageFormat::Tiff);
    }
    if bytes.len() >= 2 && &bytes[0..2] == b"BM" {
        return Some(ImageFormat::Bmp);
    }
    None
}

pub fn is_image_magic(bytes: &[u8]) -> bool {
    detect_format(bytes).is_some()
}

pub fn sniff_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    match detect_format(bytes)? {
        ImageFormat::Png => sniff_png_dimensions(bytes),
        ImageFormat::Jpeg => sniff_jpeg_dimensions(bytes),
        ImageFormat::Gif => sniff_gif_dimensions(bytes),
        ImageFormat::Webp => sniff_webp_dimensions(bytes),
        ImageFormat::Bmp => sniff_bmp_dimensions(bytes),
        ImageFormat::Heic | ImageFormat::Tiff => None,
    }
}

fn sniff_png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    (w > 0 && h > 0).then_some((w, h))
}

fn sniff_gif_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 10 {
        return None;
    }
    let w = u32::from(u16::from_le_bytes([bytes[6], bytes[7]]));
    let h = u32::from(u16::from_le_bytes([bytes[8], bytes[9]]));
    (w > 0 && h > 0).then_some((w, h))
}

fn sniff_bmp_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 26 {
        return None;
    }
    let w = i32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]).unsigned_abs();
    let h = i32::from_le_bytes([bytes[22], bytes[23], bytes[24], bytes[25]]).unsigned_abs();
    (w > 0 && h > 0).then_some((w, h))
}

fn sniff_jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2usize;
    while i + 4 <= bytes.len() {
        while i < bytes.len() && bytes[i] == 0xFF {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let marker = bytes[i];
        i += 1;
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        if matches!(marker, 0xD0..=0xD8 | 0x01) {
            continue;
        }
        if i + 2 > bytes.len() {
            break;
        }
        let seg_len = usize::from(u16::from_be_bytes([bytes[i], bytes[i + 1]]));
        if seg_len < 2 || i + seg_len > bytes.len() {
            break;
        }
        // SOF0..SOF3, SOF5..SOF7, SOF9..SOF11, SOF13..SOF15
        let is_sof = matches!(
            marker,
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF
        );
        if is_sof && seg_len >= 7 {
            let h = u32::from(u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]));
            let w = u32::from(u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]));
            if w > 0 && h > 0 {
                return Some((w, h));
            }
        }
        i += seg_len;
    }
    None
}

fn sniff_webp_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 30 {
        return None;
    }
    match &bytes[12..16] {
        b"VP8X" => {
            let w = 1 + (u32::from(bytes[24]) | (u32::from(bytes[25]) << 8) | (u32::from(bytes[26]) << 16));
            let h = 1 + (u32::from(bytes[27]) | (u32::from(bytes[28]) << 8) | (u32::from(bytes[29]) << 16));
            (w > 0 && h > 0).then_some((w, h))
        }
        b"VP8 " => {
            if bytes[23..26] != [0x9D, 0x01, 0x2A] {
                return None;
            }
            let w = u32::from(u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3FFF);
            let h = u32::from(u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3FFF);
            (w > 0 && h > 0).then_some((w, h))
        }
        b"VP8L" => {
            if bytes[20] != 0x2F {
                return None;
            }
            let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
            let w = (bits & 0x3FFF) + 1;
            let h = ((bits >> 14) & 0x3FFF) + 1;
            (w > 0 && h > 0).then_some((w, h))
        }
        _ => None,
    }
}

/// Validates PNG structure and checks IHDR/IDAT/IEND plus zlib stream integrity.
fn validate_png(bytes: &[u8]) -> Result<(u32, u32), String> {
    if bytes.len() < 33 || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("invalid PNG header".to_string());
    }
    let mut pos = 8usize;
    let mut dims = None;
    let mut idat = Vec::new();
    let mut saw_iend = false;
    while pos + 12 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]) as usize;
        let kind = &bytes[pos + 4..pos + 8];
        let data_start = pos + 8;
        let data_end = data_start.checked_add(len).ok_or("PNG chunk overflow")?;
        if data_end + 4 > bytes.len() {
            return Err("truncated PNG chunk".to_string());
        }
        let chunk_data = &bytes[data_start..data_end];
        if kind == b"IHDR" && chunk_data.len() >= 13 {
            let w = u32::from_be_bytes([chunk_data[0], chunk_data[1], chunk_data[2], chunk_data[3]]);
            let h = u32::from_be_bytes([chunk_data[4], chunk_data[5], chunk_data[6], chunk_data[7]]);
            if w == 0 || h == 0 {
                return Err("PNG has zero dimension".to_string());
            }
            dims = Some((w, h));
        } else if kind == b"IDAT" {
            idat.extend_from_slice(chunk_data);
        } else if kind == b"IEND" {
            saw_iend = true;
            break;
        }
        pos = data_end + 4;
    }
    let (w, h) = dims.ok_or("PNG missing IHDR")?;
    if !saw_iend || idat.is_empty() {
        return Err("PNG missing IDAT or IEND".to_string());
    }
    let mut decoder = ZlibDecoder::new(idat.as_slice());
    let mut probe = [0u8; 64];
    decoder
        .read(&mut probe)
        .map_err(|e| format!("corrupt PNG image data: {e}"))?;
    Ok((w, h))
}

fn validate_jpeg(bytes: &[u8]) -> Result<(u32, u32), String> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return Err("invalid JPEG header".to_string());
    }
    sniff_jpeg_dimensions(bytes).ok_or_else(|| "cannot parse JPEG dimensions (corrupt or truncated)".to_string())
}

/// Decodes, validates, normalizes format (PNG/JPEG), resizes to <= MAX_IMAGE_EDGE, and enforces MAX_IMAGE_OUTPUT_BYTES.
/// Reused across `read_image`, MCP tool images, subagents, and browser screenshots.
pub fn ingest_image_bytes(raw: &[u8], filename: String) -> Result<ImageRef, String> {
    if raw.is_empty() {
        return Err("image file is empty".to_string());
    }
    if raw.len() > MAX_IMAGE_RAW_BYTES {
        return Err(format!(
            "image file exceeds maximum raw size of {} MiB ({} bytes)",
            MAX_IMAGE_RAW_BYTES / (1024 * 1024),
            raw.len()
        ));
    }
    let fmt = detect_format(raw)
        .ok_or_else(|| "unsupported or unrecognized image format (supported: PNG, JPEG, WebP, GIF, HEIC, TIFF, BMP)".to_string())?;

    // Fast path: already PNG or JPEG within edge and byte bounds.
    if matches!(fmt, ImageFormat::Png | ImageFormat::Jpeg) && raw.len() <= MAX_IMAGE_OUTPUT_BYTES {
        let (w, h) = match fmt {
            ImageFormat::Png => validate_png(raw)?,
            ImageFormat::Jpeg => validate_jpeg(raw)?,
            _ => unreachable!(),
        };
        if w <= MAX_IMAGE_EDGE && h <= MAX_IMAGE_EDGE {
            return Ok(ImageRef {
                artifact_id: String::new(),
                mime_type: fmt.mime_type().to_string(),
                download_url: String::new(),
                inline_bytes: raw.to_vec(),
                width: w as i32,
                height: h as i32,
                filename,
            });
        }
    }

    // Need decode / resize / format conversion to PNG or JPEG.
    if let Ok((bytes, mime, w, h)) = transcode_with_platform_tools(raw, fmt) {
        if bytes.len() <= MAX_IMAGE_OUTPUT_BYTES && w > 0 && h > 0 {
            return Ok(ImageRef {
                artifact_id: String::new(),
                mime_type: mime,
                download_url: String::new(),
                inline_bytes: bytes,
                width: w as i32,
                height: h as i32,
                filename,
            });
        }
    }

    // Pure-Rust fallback for oversized PNG (works in minimal Linux containers without sips/ffmpeg/ImageMagick).
    if fmt == ImageFormat::Png {
        if let Ok((bytes, w, h)) = downscale_png_pure_rust(raw, MAX_IMAGE_EDGE) {
            if bytes.len() <= MAX_IMAGE_OUTPUT_BYTES {
                return Ok(ImageRef {
                    artifact_id: String::new(),
                    mime_type: "image/png".to_string(),
                    download_url: String::new(),
                    inline_bytes: bytes,
                    width: w as i32,
                    height: h as i32,
                    filename,
                });
            }
        }
    }

    // If WebP/GIF is small enough and no transcoder is installed on a minimal host, allow valid WebP/GIF passthrough.
    if matches!(fmt, ImageFormat::Webp | ImageFormat::Gif) && raw.len() <= MAX_IMAGE_OUTPUT_BYTES {
        if let Some((w, h)) = sniff_dimensions(raw) {
            if w <= MAX_IMAGE_EDGE && h <= MAX_IMAGE_EDGE {
                return Ok(ImageRef {
                    artifact_id: String::new(),
                    mime_type: fmt.mime_type().to_string(),
                    download_url: String::new(),
                    inline_bytes: raw.to_vec(),
                    width: w as i32,
                    height: h as i32,
                    filename,
                });
            }
        }
    }

    Err(format!(
        "failed to decode or resize {} image within {}px / {} MiB limit",
        fmt.mime_type(),
        MAX_IMAGE_EDGE,
        MAX_IMAGE_OUTPUT_BYTES / (1024 * 1024)
    ))
}

fn transcode_with_platform_tools(
    raw: &[u8],
    fmt: ImageFormat,
) -> Result<(Vec<u8>, String, u32, u32), String> {
    let dir = std::env::temp_dir().join(format!("hg-img-{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    struct CleanDir(std::path::PathBuf);
    impl Drop for CleanDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _guard = CleanDir(dir.clone());

    let input_path = dir.join(format!("in.{}", fmt.extension()));
    std::fs::write(&input_path, raw).map_err(|e| e.to_string())?;

    #[cfg(target_os = "macos")]
    {
        if let Ok(res) = transcode_via_sips(&input_path, &dir) {
            return Ok(res);
        }
    }

    // Cross-platform / Linux tool fallbacks: ImageMagick (`magick` / `convert`), `ffmpeg`, `heif-convert` + `dwebp`.
    if let Ok(res) = transcode_via_imagemagick(&input_path, &dir) {
        return Ok(res);
    }
    if let Ok(res) = transcode_via_ffmpeg(&input_path, &dir) {
        return Ok(res);
    }
    if fmt == ImageFormat::Heic {
        let intermediate = dir.join("heif.png");
        let ok = Command::new("heif-convert")
            .args([
                input_path.to_string_lossy().as_ref(),
                intermediate.to_string_lossy().as_ref(),
            ])
            .output()
            .is_ok_and(|o| o.status.success() && intermediate.exists());
        if ok {
            let png_bytes = std::fs::read(&intermediate).map_err(|e| e.to_string())?;
            if let Ok((w, h)) = validate_png(&png_bytes) {
                if w <= MAX_IMAGE_EDGE && h <= MAX_IMAGE_EDGE && png_bytes.len() <= MAX_IMAGE_OUTPUT_BYTES {
                    return Ok((png_bytes, "image/png".to_string(), w, h));
                }
                if let Ok((resized, rw, rh)) = downscale_png_pure_rust(&png_bytes, MAX_IMAGE_EDGE) {
                    if resized.len() <= MAX_IMAGE_OUTPUT_BYTES {
                        return Ok((resized, "image/png".to_string(), rw, rh));
                    }
                }
            }
        }
    }
    if fmt == ImageFormat::Webp {
        let intermediate = dir.join("webp.png");
        let ok = Command::new("dwebp")
            .args([
                input_path.to_string_lossy().as_ref(),
                "-o",
                intermediate.to_string_lossy().as_ref(),
            ])
            .output()
            .is_ok_and(|o| o.status.success() && intermediate.exists());
        if ok {
            let png_bytes = std::fs::read(&intermediate).map_err(|e| e.to_string())?;
            if let Ok((w, h)) = validate_png(&png_bytes) {
                if w <= MAX_IMAGE_EDGE && h <= MAX_IMAGE_EDGE && png_bytes.len() <= MAX_IMAGE_OUTPUT_BYTES {
                    return Ok((png_bytes, "image/png".to_string(), w, h));
                }
                if let Ok((resized, rw, rh)) = downscale_png_pure_rust(&png_bytes, MAX_IMAGE_EDGE) {
                    if resized.len() <= MAX_IMAGE_OUTPUT_BYTES {
                        return Ok((resized, "image/png".to_string(), rw, rh));
                    }
                }
            }
        }
    }
    Err("no image transcoder available".to_string())
}

#[cfg(target_os = "macos")]
fn transcode_via_sips(
    input_path: &Path,
    dir: &Path,
) -> Result<(Vec<u8>, String, u32, u32), String> {
    let probe = Command::new("/usr/bin/sips")
        .args(["-g", "pixelWidth", "-g", "pixelHeight", "-g", "hasAlpha"])
        .arg(input_path)
        .output()
        .map_err(|e| e.to_string())?;
    if !probe.status.success() {
        return Err(String::from_utf8_lossy(&probe.stderr).trim().to_string());
    }
    let info = String::from_utf8_lossy(&probe.stdout);
    let mut orig_w = 0u32;
    let mut orig_h = 0u32;
    let mut has_alpha = false;
    for line in info.lines() {
        let t = line.trim();
        if let Some(v) = t.strip_prefix("pixelWidth:") {
            orig_w = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = t.strip_prefix("pixelHeight:") {
            orig_h = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = t.strip_prefix("hasAlpha:") {
            has_alpha = v.trim().eq_ignore_ascii_case("yes");
        }
    }
    if orig_w == 0 || orig_h == 0 {
        return Err("sips could not decode image dimensions".to_string());
    }
    let needs_resample = orig_w > MAX_IMAGE_EDGE || orig_h > MAX_IMAGE_EDGE;

    // Try PNG first if image has alpha; otherwise JPEG 85 (matching Studio ImageStore).
    if has_alpha {
        let out_png = dir.join("out.png");
        let mut cmd = Command::new("/usr/bin/sips");
        cmd.args(["-s", "format", "png"]);
        if needs_resample {
            cmd.args(["-Z", &MAX_IMAGE_EDGE.to_string()]);
        }
        cmd.arg(input_path).arg("--out").arg(&out_png);
        if cmd.output().is_ok_and(|o| o.status.success()) {
            if let Ok(bytes) = std::fs::read(&out_png) {
                if bytes.len() <= MAX_IMAGE_OUTPUT_BYTES {
                    if let Ok((w, h)) = validate_png(&bytes) {
                        return Ok((bytes, "image/png".to_string(), w, h));
                    }
                }
            }
        }
    }

    for quality in ["85", "70"] {
        let out_jpg = dir.join(format!("out_{quality}.jpg"));
        let mut cmd = Command::new("/usr/bin/sips");
        cmd.args(["-s", "format", "jpeg", "-s", "formatOptions", quality]);
        if needs_resample {
            cmd.args(["-Z", &MAX_IMAGE_EDGE.to_string()]);
        }
        cmd.arg(input_path).arg("--out").arg(&out_jpg);
        let out = cmd.output().map_err(|e| e.to_string())?;
        if out.status.success() {
            let bytes = std::fs::read(&out_jpg).map_err(|e| e.to_string())?;
            if bytes.len() <= MAX_IMAGE_OUTPUT_BYTES {
                if let Ok((w, h)) = validate_jpeg(&bytes) {
                    return Ok((bytes, "image/jpeg".to_string(), w, h));
                }
            }
        }
    }
    Err("sips conversion failed or exceeded 5 MiB".to_string())
}

fn transcode_via_imagemagick(
    input_path: &Path,
    dir: &Path,
) -> Result<(Vec<u8>, String, u32, u32), String> {
    let bin = if Command::new("magick").arg("-version").output().is_ok_and(|o| o.status.success()) {
        "magick"
    } else if Command::new("convert").arg("-version").output().is_ok_and(|o| o.status.success()) {
        "convert"
    } else {
        return Err("imagemagick not installed".to_string());
    };
    let resize_arg = format!("{MAX_IMAGE_EDGE}x{MAX_IMAGE_EDGE}>");
    let first_frame = format!("{}[0]", input_path.display());
    for (ext, mime, extra) in [
        ("jpg", "image/jpeg", vec!["-quality", "85"]),
        ("png", "image/png", vec![]),
    ] {
        let out_path = dir.join(format!("im.{ext}"));
        let mut cmd = Command::new(bin);
        cmd.arg(&first_frame).args(["-auto-orient", "-resize", &resize_arg]);
        cmd.args(extra);
        cmd.arg(&out_path);
        if cmd.output().is_ok_and(|o| o.status.success()) {
            if let Ok(bytes) = std::fs::read(&out_path) {
                if bytes.len() <= MAX_IMAGE_OUTPUT_BYTES {
                    if let Some((w, h)) = sniff_dimensions(&bytes) {
                        return Ok((bytes, mime.to_string(), w, h));
                    }
                }
            }
        }
    }
    Err("imagemagick conversion failed".to_string())
}

fn transcode_via_ffmpeg(
    input_path: &Path,
    dir: &Path,
) -> Result<(Vec<u8>, String, u32, u32), String> {
    let out_jpg = dir.join("ff.jpg");
    let vf = format!(
        "scale='min({MAX_IMAGE_EDGE},iw)':'min({MAX_IMAGE_EDGE},ih)':force_original_aspect_ratio=decrease"
    );
    let out = Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-i"])
        .arg(input_path)
        .args(["-frames:v", "1", "-vf", &vf, "-q:v", "3"])
        .arg(&out_jpg)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("ffmpeg failed".to_string());
    }
    let bytes = std::fs::read(&out_jpg).map_err(|e| e.to_string())?;
    if bytes.len() <= MAX_IMAGE_OUTPUT_BYTES {
        if let Ok((w, h)) = validate_jpeg(&bytes) {
            return Ok((bytes, "image/jpeg".to_string(), w, h));
        }
    }
    Err("ffmpeg output invalid or too large".to_string())
}

/// Pure-Rust PNG decoder + nearest/box downscaler + PNG encoder for 8-bit RGB/RGBA/Gray/GrayA PNGs.
fn downscale_png_pure_rust(bytes: &[u8], max_edge: u32) -> Result<(Vec<u8>, u32, u32), String> {
    if bytes.len() < 33 || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("invalid png".to_string());
    }
    let mut pos = 8usize;
    let mut w = 0u32;
    let mut h = 0u32;
    let mut bit_depth = 0u8;
    let mut color_type = 0u8;
    let mut interlace = 0u8;
    let mut idat = Vec::new();
    while pos + 12 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]) as usize;
        let kind = &bytes[pos + 4..pos + 8];
        let start = pos + 8;
        let end = start.checked_add(len).ok_or("overflow")?;
        if end + 4 > bytes.len() {
            return Err("truncated".to_string());
        }
        let data = &bytes[start..end];
        if kind == b"IHDR" && data.len() >= 13 {
            w = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
            h = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
            bit_depth = data[8];
            color_type = data[9];
            interlace = data[12];
        } else if kind == b"IDAT" {
            idat.extend_from_slice(data);
        } else if kind == b"IEND" {
            break;
        }
        pos = end + 4;
    }
    if w == 0 || h == 0 || bit_depth != 8 || interlace != 0 {
        return Err("unsupported PNG encoding for pure-Rust resizer".to_string());
    }
    let bpp: usize = match color_type {
        0 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => return Err("unsupported PNG color type".to_string()),
    };
    let stride = (w as usize) * bpp;
    let expected = (stride + 1) * (h as usize);
    let mut raw = Vec::with_capacity(expected);
    ZlibDecoder::new(idat.as_slice())
        .read_to_end(&mut raw)
        .map_err(|e| e.to_string())?;
    if raw.len() < expected {
        return Err("short PNG scanlines".to_string());
    }
    let mut pixels = vec![0u8; stride * (h as usize)];
    for y in 0..(h as usize) {
        let filter = raw[y * (stride + 1)];
        let src = &raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        for x in 0..stride {
            let a = if x >= bpp { pixels[y * stride + x - bpp] } else { 0 };
            let b = if y > 0 { pixels[(y - 1) * stride + x] } else { 0 };
            let c = if x >= bpp && y > 0 {
                pixels[(y - 1) * stride + x - bpp]
            } else {
                0
            };
            let recon = match filter {
                0 => src[x],
                1 => src[x].wrapping_add(a),
                2 => src[x].wrapping_add(b),
                3 => src[x].wrapping_add(((u16::from(a) + u16::from(b)) / 2) as u8),
                4 => src[x].wrapping_add(paeth(a, b, c)),
                _ => return Err("invalid PNG filter".to_string()),
            };
            pixels[y * stride + x] = recon;
        }
    }
    let scale = (f64::from(max_edge) / f64::from(w.max(h))).min(1.0);
    let nw = ((f64::from(w) * scale).round() as u32).max(1);
    let nh = ((f64::from(h) * scale).round() as u32).max(1);
    let nstride = (nw as usize) * bpp;
    let mut out_scanlines = Vec::with_capacity((nstride + 1) * (nh as usize));
    for ny in 0..(nh as usize) {
        out_scanlines.push(0u8); // filter None
        let sy = ((ny as u64) * u64::from(h) / u64::from(nh)) as usize;
        for nx in 0..(nw as usize) {
            let sx = ((nx as u64) * u64::from(w) / u64::from(nw)) as usize;
            let base = sy * stride + sx * bpp;
            out_scanlines.extend_from_slice(&pixels[base..base + bpp]);
        }
    }
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
    std::io::Write::write_all(&mut enc, &out_scanlines).map_err(|e| e.to_string())?;
    let compressed = enc.finish().map_err(|e| e.to_string())?;
    let mut png = Vec::with_capacity(compressed.len() + 64);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&nw.to_be_bytes());
    ihdr[4..8].copy_from_slice(&nh.to_be_bytes());
    ihdr[8] = 8;
    ihdr[9] = color_type;
    write_png_chunk(&mut png, b"IHDR", &ihdr);
    write_png_chunk(&mut png, b"IDAT", &compressed);
    write_png_chunk(&mut png, b"IEND", &[]);
    Ok((png, nw, nh))
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let a_i = i32::from(a);
    let b_i = i32::from(b);
    let c_i = i32::from(c);
    let p = a_i + b_i - c_i;
    let pa = (p - a_i).abs();
    let pb = (p - b_i).abs();
    let pc = (p - c_i).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn crc32_ieee(kind: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in kind.iter().chain(data.iter()) {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn write_png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&crc32_ieee(kind, data).to_be_bytes());
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn make_test_png(w: u32, h: u32) -> Vec<u8> {
        let mut scanlines = Vec::new();
        for _ in 0..h {
            scanlines.push(0u8);
            for _ in 0..w {
                scanlines.extend_from_slice(&[200, 100, 50, 255]);
            }
        }
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
        std::io::Write::write_all(&mut enc, &scanlines).unwrap();
        let idat = enc.finish().unwrap();
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut ihdr = [0u8; 13];
        ihdr[0..4].copy_from_slice(&w.to_be_bytes());
        ihdr[4..8].copy_from_slice(&h.to_be_bytes());
        ihdr[8] = 8;
        ihdr[9] = 6;
        write_png_chunk(&mut png, b"IHDR", &ihdr);
        write_png_chunk(&mut png, b"IDAT", &idat);
        write_png_chunk(&mut png, b"IEND", &[]);
        png
    }

    #[test]
    fn ingests_small_png_and_downscales_large_png() {
        let small = make_test_png(64, 32);
        let ref1 = ingest_image_bytes(&small, "small.png".into()).unwrap();
        assert_eq!(ref1.mime_type, "image/png");
        assert_eq!(ref1.width, 64);
        assert_eq!(ref1.height, 32);

        let large = make_test_png(2400, 1200);
        let ref2 = ingest_image_bytes(&large, "large.png".into()).unwrap();
        assert!(ref2.width <= MAX_IMAGE_EDGE as i32);
        assert!(ref2.height <= MAX_IMAGE_EDGE as i32);
        assert!(ref2.width > 0 && ref2.height > 0);
    }

    #[test]
    fn rejects_corrupt_or_non_image_bytes() {
        assert!(ingest_image_bytes(b"hello world", "text.txt".into()).is_err());
        assert!(ingest_image_bytes(b"\x89PNG\r\n\x1a\ncorrupt", "bad.png".into()).is_err());
    }
}
