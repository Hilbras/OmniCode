//! Image decode, resize, region crop, full-resolution passthrough and
//! budget-bounded re-encoding (spec 0023c). Formats: PNG, JPEG, WebP and GIF
//! (first frame).

use std::io::Cursor;

use ::image::{ImageReader, RgbaImage};

use crate::MediaError;
use crate::codec::{encode_full_resolution, encode_within_budget, fit_within_edge};
use crate::limits::{
    DEFAULT_INLINE_IMAGE_BYTE_BUDGET, DEFAULT_READ_BYTE_BUDGET, MAX_DECODE_PIXELS,
    MAX_IMAGE_DECODE_BYTES, MAX_IMAGE_EDGE_PX,
};

/// Rectangle crop in original-image pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// How the delivered image relates to the original.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    Untouched,
    Downsampled,
    Crop,
    Full,
}

impl Delivery {
    pub fn as_str(self) -> &'static str {
        match self {
            Delivery::Untouched => "untouched",
            Delivery::Downsampled => "downsampled",
            Delivery::Crop => "crop",
            Delivery::Full => "full",
        }
    }
}

/// Image processing options (config `[image]` bounds plus read-back flags).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageReadOptions {
    pub max_edge_px: u32,
    pub read_byte_budget: usize,
    pub inline_byte_budget: usize,
    pub region: Option<Region>,
    pub full_resolution: bool,
}

impl Default for ImageReadOptions {
    fn default() -> Self {
        Self {
            max_edge_px: MAX_IMAGE_EDGE_PX,
            read_byte_budget: DEFAULT_READ_BYTE_BUDGET,
            inline_byte_budget: DEFAULT_INLINE_IMAGE_BYTE_BUDGET,
            region: None,
            full_resolution: false,
        }
    }
}

/// Result of reading an image for the model. `bytes` is the processed payload
/// (suitable for CAS storage); dimensions are the delivered image size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageResult {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
    pub width: u32,
    pub height: u32,
    pub original_width: u32,
    pub original_height: u32,
    pub delivery: Delivery,
    pub region: Option<Region>,
    pub resized: bool,
    pub changed: bool,
    pub original_bytes: usize,
    pub final_bytes: usize,
}

/// Decode, resize/crop and budget-fit one image.
pub fn process_image(
    bytes: &[u8],
    mime: &str,
    options: &ImageReadOptions,
) -> Result<ImageResult, MediaError> {
    if bytes.is_empty() {
        return Err(MediaError::Empty);
    }
    let mime_static = supported_mime(mime)?;
    let options = ImageReadOptions {
        max_edge_px: options.max_edge_px.max(1),
        read_byte_budget: options.read_byte_budget.max(1),
        inline_byte_budget: options.inline_byte_budget.max(1),
        ..*options
    };
    let (original_width, original_height) = sniff_dimensions(bytes)?;
    if original_width as u64 * original_height as u64 > MAX_DECODE_PIXELS {
        return Err(MediaError::TooManyPixels {
            width: original_width,
            height: original_height,
            limit: MAX_DECODE_PIXELS,
        });
    }
    // Bound the decoded RGBA allocation (4 bytes/pixel) before decoding: a
    // small compressed image can otherwise expand far past the source cap.
    let rgba_bytes = original_width as u64 * original_height as u64 * 4;
    if rgba_bytes > MAX_IMAGE_DECODE_BYTES as u64 {
        return Err(MediaError::DecodeTooLarge {
            bytes: rgba_bytes.min(usize::MAX as u64) as usize,
            limit: MAX_IMAGE_DECODE_BYTES,
        });
    }

    if let Some(region) = options.region {
        if bytes.len() > MAX_IMAGE_DECODE_BYTES {
            return Err(MediaError::DecodeTooLarge {
                bytes: bytes.len(),
                limit: MAX_IMAGE_DECODE_BYTES,
            });
        }
        let source = decode_rgba(bytes)?;
        let applied = validate_region(region, source.width(), source.height())?;
        let x = applied.x as u64;
        let y = applied.y as u64;
        let crop =
            ::image::imageops::crop_imm(&source, x as u32, y as u32, applied.width, applied.height)
                .to_image();
        if options.full_resolution {
            let encoded = encode_full_resolution(&crop, mime_static != "image/jpeg")?;
            if encoded.bytes.len() > options.inline_byte_budget {
                return Err(MediaError::RegionBudget {
                    bytes: encoded.bytes.len(),
                    limit: options.inline_byte_budget,
                });
            }
            let final_bytes = encoded.bytes.len();
            return Ok(ImageResult {
                bytes: encoded.bytes,
                mime: encoded.mime,
                width: applied.width,
                height: applied.height,
                original_width,
                original_height,
                delivery: Delivery::Crop,
                region: Some(applied),
                resized: false,
                changed: false,
                original_bytes: bytes.len(),
                final_bytes,
            });
        }
        let fitted = fit_within_edge(&crop, options.max_edge_px);
        let resized = fitted.width() != applied.width || fitted.height() != applied.height;
        let encoded = encode_within_budget(
            &fitted,
            mime_static != "image/jpeg",
            options.inline_byte_budget,
        )?;
        if encoded.bytes.len() > options.inline_byte_budget {
            return Err(MediaError::RegionBudget {
                bytes: encoded.bytes.len(),
                limit: options.inline_byte_budget,
            });
        }
        let (width, height) = (fitted.width(), fitted.height());
        let final_bytes = encoded.bytes.len();
        return Ok(ImageResult {
            bytes: encoded.bytes,
            mime: encoded.mime,
            width,
            height,
            original_width,
            original_height,
            delivery: Delivery::Crop,
            region: Some(applied),
            resized,
            changed: true,
            original_bytes: bytes.len(),
            final_bytes,
        });
    }

    if options.full_resolution {
        if bytes.len() > options.inline_byte_budget {
            return Err(MediaError::FullResolutionTooLarge {
                bytes: bytes.len(),
                limit: options.inline_byte_budget,
            });
        }
        return Ok(ImageResult {
            bytes: bytes.to_vec(),
            mime: mime_static,
            width: original_width,
            height: original_height,
            original_width,
            original_height,
            delivery: Delivery::Full,
            region: None,
            resized: false,
            changed: false,
            original_bytes: bytes.len(),
            final_bytes: bytes.len(),
        });
    }

    let within_bytes = bytes.len() <= options.read_byte_budget;
    let within_edge = original_width.max(original_height) <= options.max_edge_px;
    if within_bytes && within_edge {
        return Ok(ImageResult {
            bytes: bytes.to_vec(),
            mime: mime_static,
            width: original_width,
            height: original_height,
            original_width,
            original_height,
            delivery: Delivery::Untouched,
            region: None,
            resized: false,
            changed: false,
            original_bytes: bytes.len(),
            final_bytes: bytes.len(),
        });
    }
    if bytes.len() > MAX_IMAGE_DECODE_BYTES && bytes.len() > options.read_byte_budget {
        return Err(MediaError::Budget {
            bytes: bytes.len(),
            limit: options.read_byte_budget,
            max_edge: options.max_edge_px,
        });
    }
    let source = decode_rgba(bytes)?;
    let fitted = fit_within_edge(&source, options.max_edge_px);
    let resized = fitted.width() != original_width || fitted.height() != original_height;
    let encoded = encode_within_budget(
        &fitted,
        mime_static != "image/jpeg",
        options.read_byte_budget,
    )?;
    if encoded.bytes.len() > options.read_byte_budget {
        return Err(MediaError::Budget {
            bytes: encoded.bytes.len(),
            limit: options.read_byte_budget,
            max_edge: options.max_edge_px,
        });
    }
    let (width, height) = (fitted.width(), fitted.height());
    let final_bytes = encoded.bytes.len();
    let changed = resized || final_bytes != bytes.len() || encoded.mime != mime_static;
    Ok(ImageResult {
        bytes: encoded.bytes,
        mime: encoded.mime,
        width,
        height,
        original_width,
        original_height,
        delivery: Delivery::Downsampled,
        region: None,
        resized,
        changed,
        original_bytes: bytes.len(),
        final_bytes,
    })
}

fn supported_mime(mime: &str) -> Result<&'static str, MediaError> {
    let lower = mime.trim().to_ascii_lowercase();
    let base = lower.split(';').next().unwrap_or(&lower).trim();
    match base {
        "image/png" => Ok("image/png"),
        "image/jpeg" | "image/jpg" => Ok("image/jpeg"),
        "image/gif" => Ok("image/gif"),
        "image/webp" => Ok("image/webp"),
        _ => Err(MediaError::UnsupportedFormat {
            mime: base.to_string(),
        }),
    }
}

fn sniff_dimensions(bytes: &[u8]) -> Result<(u32, u32), MediaError> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| MediaError::Decode {
            reason: error.to_string(),
        })?;
    reader
        .into_dimensions()
        .map_err(|error| MediaError::Decode {
            reason: error.to_string(),
        })
}

fn decode_rgba(bytes: &[u8]) -> Result<RgbaImage, MediaError> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| MediaError::Decode {
            reason: error.to_string(),
        })?;
    let image = reader.decode().map_err(|error| MediaError::Decode {
        reason: error.to_string(),
    })?;
    Ok(image.to_rgba8())
}

fn validate_region(region: Region, width: u32, height: u32) -> Result<Region, MediaError> {
    if region.width == 0 || region.height == 0 {
        return Err(MediaError::InvalidRegion(
            "width and height must be at least 1".to_string(),
        ));
    }
    if region.x >= width || region.y >= height {
        return Err(MediaError::OutOfBounds {
            x: region.x,
            y: region.y,
            width: region.width,
            height: region.height,
            image_width: width,
            image_height: height,
        });
    }
    Ok(Region {
        x: region.x,
        y: region.y,
        width: region.width.min(width - region.x),
        height: region.height.min(height - region.y),
    })
}
