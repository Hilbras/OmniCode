//! Image encoding, downscaling and budget-fitting ladders (spec 0023c).

use ::image::codecs::jpeg::JpegEncoder;
use ::image::codecs::png::{CompressionType, FilterType, PngEncoder};
use ::image::imageops::FilterType as ResizeFilter;
use ::image::{ExtendedColorType, ImageEncoder, RgbaImage};

use crate::MediaError;
use crate::limits::{
    FALLBACK_EDGES_PX, JPEG_FULL_RESOLUTION_QUALITY, JPEG_QUALITY_STEPS, PNG_RESCALE_FLOOR_PX,
};

pub(crate) struct Encoded {
    pub(crate) bytes: Vec<u8>,
    pub(crate) mime: &'static str,
}

pub(crate) fn fit_within_edge(image: &RgbaImage, edge: u32) -> RgbaImage {
    fit_to_edge(image, edge).unwrap_or_else(|| image.clone())
}

fn fit_to_edge(image: &RgbaImage, edge: u32) -> Option<RgbaImage> {
    let longest = image.width().max(image.height());
    if longest <= edge || longest == 0 {
        return None;
    }
    let factor = edge as f64 / longest as f64;
    let width = ((image.width() as f64 * factor).round() as u32).max(1);
    let height = ((image.height() as f64 * factor).round() as u32).max(1);
    Some(::image::imageops::resize(
        image,
        width,
        height,
        ResizeFilter::Triangle,
    ))
}

fn encode_png(image: &RgbaImage) -> Result<Vec<u8>, MediaError> {
    let mut buffer = Vec::new();
    let encoder =
        PngEncoder::new_with_quality(&mut buffer, CompressionType::Best, FilterType::Adaptive);
    encoder
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgba8,
        )
        .map_err(|error| MediaError::Encode {
            reason: error.to_string(),
        })?;
    Ok(buffer)
}

fn encode_jpeg(image: &RgbaImage, quality: u8) -> Result<Vec<u8>, MediaError> {
    let rgb = ::image::DynamicImage::ImageRgba8(image.clone()).to_rgb8();
    let mut buffer = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut buffer, quality);
    encoder
        .encode(&rgb, rgb.width(), rgb.height(), ExtendedColorType::Rgb8)
        .map_err(|error| MediaError::Encode {
            reason: error.to_string(),
        })?;
    Ok(buffer)
}

pub(crate) fn encode_full_resolution(
    image: &RgbaImage,
    prefer_lossless: bool,
) -> Result<Encoded, MediaError> {
    if prefer_lossless {
        Ok(Encoded {
            bytes: encode_png(image)?,
            mime: "image/png",
        })
    } else {
        Ok(Encoded {
            bytes: encode_jpeg(image, JPEG_FULL_RESOLUTION_QUALITY)?,
            mime: "image/jpeg",
        })
    }
}

fn try_offer(best: &mut Option<Encoded>, encoded: Encoded, budget: usize) -> Option<Encoded> {
    if encoded.bytes.len() <= budget {
        return Some(encoded);
    }
    if best
        .as_ref()
        .is_none_or(|current| encoded.bytes.len() < current.bytes.len())
    {
        *best = Some(encoded);
    }
    None
}

fn jpeg_ladder(
    image: &RgbaImage,
    budget: usize,
    best: &mut Option<Encoded>,
) -> Result<Option<Encoded>, MediaError> {
    for quality in JPEG_QUALITY_STEPS {
        let encoded = Encoded {
            bytes: encode_jpeg(image, quality)?,
            mime: "image/jpeg",
        };
        if let Some(found) = try_offer(best, encoded, budget) {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

pub(crate) fn encode_within_budget(
    image: &RgbaImage,
    prefer_lossless: bool,
    budget: usize,
) -> Result<Encoded, MediaError> {
    let mut best: Option<Encoded> = None;
    if prefer_lossless {
        let png = Encoded {
            bytes: encode_png(image)?,
            mime: "image/png",
        };
        if let Some(found) = try_offer(&mut best, png, budget) {
            return Ok(found);
        }
        let mut current = image.clone();
        for edge in FALLBACK_EDGES_PX {
            if edge < PNG_RESCALE_FLOOR_PX {
                break;
            }
            let Some(next) = fit_to_edge(&current, edge) else {
                continue;
            };
            current = next;
            let png = Encoded {
                bytes: encode_png(&current)?,
                mime: "image/png",
            };
            if let Some(found) = try_offer(&mut best, png, budget) {
                return Ok(found);
            }
        }
        if let Some(found) = jpeg_ladder(&current, budget, &mut best)? {
            return Ok(found);
        }
        for edge in FALLBACK_EDGES_PX {
            if edge >= PNG_RESCALE_FLOOR_PX {
                continue;
            }
            let Some(next) = fit_to_edge(&current, edge) else {
                continue;
            };
            current = next;
            if let Some(found) = jpeg_ladder(&current, budget, &mut best)? {
                return Ok(found);
            }
        }
    } else {
        let mut current = image.clone();
        if let Some(found) = jpeg_ladder(&current, budget, &mut best)? {
            return Ok(found);
        }
        for edge in FALLBACK_EDGES_PX {
            let Some(next) = fit_to_edge(&current, edge) else {
                continue;
            };
            current = next;
            if let Some(found) = jpeg_ladder(&current, budget, &mut best)? {
                return Ok(found);
            }
        }
    }
    best.ok_or_else(|| MediaError::Encode {
        reason: "no encoded candidate fit the request".to_string(),
    })
}
