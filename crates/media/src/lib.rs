//! Media decoding, type detection, limits and video frame extraction
//! (spec 0023c).

mod codec;
pub mod image;
pub mod limits;

pub use crate::image::{Delivery, ImageReadOptions, ImageResult, Region, process_image};
pub use limits::*;

use std::path::Path;

/// Media category accepted by `ReadMediaFile`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Video,
}

/// Result of sniffing a file's type from magic bytes and extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectedType {
    Image { mime: &'static str },
    Video { mime: &'static str },
    Text,
    Unknown,
}

impl DetectedType {
    pub fn kind(self) -> Option<MediaKind> {
        match self {
            DetectedType::Image { .. } => Some(MediaKind::Image),
            DetectedType::Video { .. } => Some(MediaKind::Video),
            _ => None,
        }
    }
}

/// Typed media errors; [`MediaError::render`] produces the model-facing copy.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MediaError {
    #[error("the media file is empty")]
    Empty,
    #[error("media file is {size} bytes, over the {limit}-byte limit")]
    TooLarge { size: u64, limit: u64 },
    #[error("image is too large to decode safely ({bytes} bytes, limit {limit})")]
    DecodeTooLarge { bytes: usize, limit: usize },
    #[error("image pixel dimensions are too large to decode")]
    TooManyPixels { width: u32, height: u32, limit: u64 },
    #[error("unsupported image format: {mime}")]
    UnsupportedFormat { mime: String },
    #[error("image could not be decoded: {reason}")]
    Decode { reason: String },
    #[error("image could not be encoded: {reason}")]
    Encode { reason: String },
    #[error("image did not fit the byte budget after compression")]
    Budget {
        bytes: usize,
        limit: usize,
        max_edge: u32,
    },
    #[error("full_resolution image is too large")]
    FullResolutionTooLarge { bytes: usize, limit: usize },
    #[error("cropped region encodes over the byte budget")]
    RegionBudget { bytes: usize, limit: usize },
    #[error("invalid region: {0}")]
    InvalidRegion(String),
    #[error("region is outside the image bounds")]
    OutOfBounds {
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        image_width: u32,
        image_height: u32,
    },
    #[error("video frame extraction is unavailable: {reason}")]
    VideoFrameExtract { reason: String },
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
    #[error("io error: {0}")]
    Io(String),
}

impl MediaError {
    /// Model-facing message with guidance for the named file.
    pub fn render(&self, path: &str) -> String {
        match self {
            MediaError::Empty => format!("\"{path}\" is empty."),
            MediaError::TooLarge { size, limit } => format!(
                "\"{path}\" is {size} bytes, which exceeds the maximum {}MB for media files.",
                limit / (1024 * 1024)
            ),
            MediaError::DecodeTooLarge { bytes, limit } => format!(
                "Image is too large to process safely for region or full_resolution ({bytes} bytes; \
                 safe decode limit {limit} bytes). The original image was not sent to the model. \
                 Do not retry the same file unchanged. Use Bash or an available image-processing \
                 tool to create a smaller copy or crop the needed region into a separate file, \
                 then call ReadMediaFile on the resulting file."
            ),
            MediaError::TooManyPixels {
                width,
                height,
                limit,
            } => format!(
                "The image ({width}x{height} pixels) is too large to decode (limit {limit} pixels). \
                 Create a smaller copy and call ReadMediaFile on it."
            ),
            MediaError::UnsupportedFormat { mime } => format!(
                "\"{path}\" is an {mime} image, which this runtime cannot decode. Convert it to \
                 PNG or JPEG first, then read the converted file."
            ),
            MediaError::Decode { reason } => {
                format!("\"{path}\" could not be decoded as an image: {reason}")
            }
            MediaError::Encode { reason } => {
                format!("\"{path}\" could not be encoded for reading: {reason}")
            }
            MediaError::Budget {
                bytes,
                limit,
                max_edge,
            } => format!(
                "Image is too large to send safely after compression ({bytes} bytes; limit {limit} \
                 bytes and {max_edge}px on the longest edge). The original image was not sent to \
                 the model. Do not retry the same file unchanged. Use Bash or an available \
                 image-processing tool to create a smaller copy within both limits, then call \
                 ReadMediaFile on the smaller copy."
            ),
            MediaError::FullResolutionTooLarge { bytes, limit } => format!(
                "\"{path}\" is {bytes} bytes, over the {limit}-byte per-image limit, so \
                 full_resolution cannot be honored. Use region to view a crop at full fidelity \
                 instead."
            ),
            MediaError::RegionBudget { bytes, limit } => format!(
                "The cropped region encodes to {bytes} bytes, over the {limit}-byte per-image \
                 limit. Choose a smaller region, or allow downscaling."
            ),
            MediaError::InvalidRegion(message) => format!("Invalid region: {message}"),
            MediaError::OutOfBounds {
                x,
                y,
                width,
                height,
                image_width,
                image_height,
            } => format!(
                "Region (x={x}, y={y}, width={width}, height={height}) lies outside the \
                 {image_width}x{image_height} image."
            ),
            MediaError::VideoFrameExtract { reason } => format!(
                "Video frame extraction is unavailable for \"{path}\": {reason}. Install ffmpeg \
                 (or set OMNICODE_FFMPEG) and retry, or extract a frame with Bash and read the \
                 resulting image with ReadMediaFile."
            ),
            MediaError::InvalidArgument(message) => message.clone(),
            MediaError::Io(message) => format!("cannot read \"{path}\": {message}"),
        }
    }
}

/// Extract a video's first frame as PNG bytes using `ffmpeg` (`OMNICODE_FFMPEG`
/// overrides the command). Missing/failed extraction is a typed error.
pub fn extract_video_frame(path: &Path) -> Result<Vec<u8>, MediaError> {
    let command = std::env::var("OMNICODE_FFMPEG")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "ffmpeg".to_string());
    extract_video_frame_with(&command, path)
}

/// Test seam: extract with an explicit command name.
pub fn extract_video_frame_with(command: &str, path: &Path) -> Result<Vec<u8>, MediaError> {
    let output = std::process::Command::new(command)
        .args(["-v", "error", "-i"])
        .arg(path)
        .args([
            "-frames:v",
            "1",
            "-f",
            "image2pipe",
            "-vcodec",
            "png",
            "pipe:1",
        ])
        .output()
        .map_err(|error| MediaError::VideoFrameExtract {
            reason: format!("could not run {command}: {error}"),
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let reason = if stderr.is_empty() {
            format!("{command} exited with {}", output.status)
        } else {
            format!("{command}: {stderr}")
        };
        return Err(MediaError::VideoFrameExtract { reason });
    }
    if output.stdout.is_empty() {
        return Err(MediaError::VideoFrameExtract {
            reason: "no frame was produced".to_string(),
        });
    }
    if output.stdout.len() > MAX_VIDEO_FRAME_BYTES {
        return Err(MediaError::VideoFrameExtract {
            reason: "the extracted frame exceeds the size cap".to_string(),
        });
    }
    Ok(output.stdout)
}

/// Detect a file's type from magic bytes (first [`MEDIA_SNIFF_BYTES`]) with
/// extension fallbacks. Text files are recognized so the tool can direct the
/// model to `Read`.
pub fn detect_file_type(path: &Path, header: &[u8]) -> DetectedType {
    if let Some(detected) = sniff_magic(header) {
        return detected;
    }
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .unwrap_or_default();
    if let Some(mime) = image_mime_for_ext(&ext) {
        return DetectedType::Image { mime };
    }
    if let Some(mime) = video_mime_for_ext(&ext) {
        return DetectedType::Video { mime };
    }
    if matches!(ext.as_str(), "svg") {
        return DetectedType::Text;
    }
    if looks_like_text(header) {
        DetectedType::Text
    } else {
        DetectedType::Unknown
    }
}

fn sniff_magic(header: &[u8]) -> Option<DetectedType> {
    if starts_with(header, &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        return Some(DetectedType::Image { mime: "image/png" });
    }
    if starts_with(header, &[0xff, 0xd8, 0xff]) {
        return Some(DetectedType::Image { mime: "image/jpeg" });
    }
    if starts_with(header, b"GIF87a") || starts_with(header, b"GIF89a") {
        return Some(DetectedType::Image { mime: "image/gif" });
    }
    if header.len() >= 12 && &header[0..4] == b"RIFF" && &header[8..12] == b"WEBP" {
        return Some(DetectedType::Image { mime: "image/webp" });
    }
    if header.len() >= 12 && &header[0..4] == b"RIFF" && &header[8..12] == b"AVI " {
        return Some(DetectedType::Video {
            mime: "video/x-msvideo",
        });
    }
    if starts_with(header, b"BM") && !looks_like_text(header) {
        return Some(DetectedType::Image { mime: "image/bmp" });
    }
    if starts_with(header, &[b'I', b'I', 0x2a, 0x00])
        || starts_with(header, &[b'M', b'M', 0x00, 0x2a])
    {
        return Some(DetectedType::Image { mime: "image/tiff" });
    }
    if starts_with(header, &[0x00, 0x00, 0x01, 0x00]) {
        return Some(DetectedType::Image {
            mime: "image/x-icon",
        });
    }
    if starts_with(header, &[0x1a, 0x45, 0xdf, 0xa3]) {
        return Some(DetectedType::Video { mime: "video/webm" });
    }
    if starts_with(header, &[0x30, 0x26, 0xb2, 0x75, 0x8e, 0x66, 0xcf, 0x11]) {
        return Some(DetectedType::Video {
            mime: "video/x-ms-asf",
        });
    }
    if header.len() >= 12 && &header[4..8] == b"ftyp" {
        let brand = String::from_utf8_lossy(&header[8..12])
            .to_ascii_lowercase()
            .trim_matches(|c: char| c.is_whitespace() || c == '\0')
            .to_string();
        if matches!(brand.as_str(), "avif" | "avis") {
            return Some(DetectedType::Image { mime: "image/avif" });
        }
        if matches!(brand.as_str(), "heic" | "heif" | "heix" | "hevc") {
            return Some(DetectedType::Image { mime: "image/heic" });
        }
        if matches!(brand.as_str(), "mif1" | "msf1") {
            return Some(DetectedType::Image { mime: "image/heif" });
        }
        return Some(DetectedType::Video {
            mime: if brand == "qt" {
                "video/quicktime"
            } else {
                "video/mp4"
            },
        });
    }
    None
}

fn image_mime_for_ext(ext: &str) -> Option<&'static str> {
    match ext {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "bmp" => Some("image/bmp"),
        "tif" | "tiff" => Some("image/tiff"),
        "ico" => Some("image/x-icon"),
        "avif" => Some("image/avif"),
        "heic" | "heif" => Some("image/heic"),
        _ => None,
    }
}

fn video_mime_for_ext(ext: &str) -> Option<&'static str> {
    match ext {
        "mp4" | "m4v" => Some("video/mp4"),
        "mov" => Some("video/quicktime"),
        "webm" => Some("video/webm"),
        "mkv" => Some("video/x-matroska"),
        "avi" => Some("video/x-msvideo"),
        "3gp" => Some("video/3gpp"),
        "mpg" | "mpeg" => Some("video/mpeg"),
        _ => None,
    }
}

fn looks_like_text(header: &[u8]) -> bool {
    if header.is_empty() || header.contains(&0) {
        return false;
    }
    match std::str::from_utf8(header) {
        Ok(_) => true,
        Err(error) => error.error_len().is_none(),
    }
}

fn starts_with(header: &[u8], prefix: &[u8]) -> bool {
    header.len() >= prefix.len() && &header[..prefix.len()] == prefix
}
