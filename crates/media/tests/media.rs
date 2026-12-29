//! Media crate tests: fixtures for PNG/JPEG/GIF/WebP, resize, region crop,
//! full resolution, budget limits, corrupt input and video typed errors.

use std::io::Cursor;

use omnicode_media::limits::{DEFAULT_READ_BYTE_BUDGET, MAX_IMAGE_DECODE_BYTES, MAX_MEDIA_BYTES};
use omnicode_media::{
    Delivery, DetectedType, ImageReadOptions, MediaError, Region, detect_file_type,
    extract_video_frame_with, process_image,
};

fn png_bytes(width: u32, height: u32) -> Vec<u8> {
    let image = ::image::RgbaImage::from_fn(width, height, |x, y| {
        ::image::Rgba([(x % 256) as u8, (y % 256) as u8, 128, 255])
    });
    encode_png(&image)
}

fn encode_png(image: &::image::RgbaImage) -> Vec<u8> {
    use ::image::ImageEncoder;
    let mut buffer = Vec::new();
    ::image::codecs::png::PngEncoder::new(&mut buffer)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            ::image::ExtendedColorType::Rgba8,
        )
        .unwrap();
    buffer
}

fn jpeg_bytes(width: u32, height: u32) -> Vec<u8> {
    let image = ::image::RgbaImage::from_fn(width, height, |x, y| {
        ::image::Rgba([(x * 5 % 256) as u8, (y * 5 % 256) as u8, 80, 255])
    });
    let rgb = ::image::DynamicImage::ImageRgba8(image).to_rgb8();
    let mut buffer = Vec::new();
    let mut encoder = ::image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buffer, 85);
    encoder
        .encode(
            &rgb,
            rgb.width(),
            rgb.height(),
            ::image::ExtendedColorType::Rgb8,
        )
        .unwrap();
    buffer
}

fn gif_bytes(width: u32, height: u32) -> Vec<u8> {
    let image =
        ::image::RgbaImage::from_fn(width, height, |_, _| ::image::Rgba([30, 180, 90, 255]));
    let mut buffer = Vec::new();
    {
        let mut encoder = ::image::codecs::gif::GifEncoder::new(&mut buffer);
        encoder
            .encode(
                image.as_raw(),
                width,
                height,
                ::image::ExtendedColorType::Rgba8,
            )
            .unwrap();
    }
    buffer
}

fn webp_bytes() -> Vec<u8> {
    hex(
        "524946463a00000057454250565038202e000000b001009d012a0400040001402625a00274ba0004300000fef1dc8ff80dd7c5b4cbffbd82ffdd82ffdd82ff5b0000",
    )
}

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&text[index..index + 2], 16).unwrap())
        .collect()
}

fn options() -> ImageReadOptions {
    ImageReadOptions {
        read_byte_budget: DEFAULT_READ_BYTE_BUDGET,
        ..ImageReadOptions::default()
    }
}

#[test]
fn decodes_supported_formats_untouched() {
    let cases = [
        ("png", "image/png", png_bytes(16, 8)),
        ("jpg", "image/jpeg", jpeg_bytes(16, 8)),
        ("gif", "image/gif", gif_bytes(16, 8)),
        ("webp", "image/webp", webp_bytes()),
    ];
    for (label, mime, bytes) in cases {
        let result = process_image(&bytes, mime, &options())
            .unwrap_or_else(|error| panic!("{label} decode failed: {}", error.render(label)));
        assert_eq!(result.delivery, Delivery::Untouched, "{label}");
        assert_eq!(result.mime, mime, "{label}");
        assert_eq!(result.original_bytes, bytes.len(), "{label}");
        assert!(!result.changed, "{label}");
        if label == "webp" {
            assert_eq!((result.width, result.height), (4, 4));
        } else {
            assert_eq!((result.width, result.height), (16, 8), "{label}");
        }
    }
}

#[test]
fn resizes_to_max_edge_and_respects_budget() {
    let bytes = png_bytes(800, 400);
    let result = process_image(
        &bytes,
        "image/png",
        &ImageReadOptions {
            max_edge_px: 200,
            read_byte_budget: DEFAULT_READ_BYTE_BUDGET,
            ..ImageReadOptions::default()
        },
    )
    .unwrap();
    assert_eq!(result.delivery, Delivery::Downsampled);
    assert_eq!((result.width, result.height), (200, 100));
    assert_eq!((result.original_width, result.original_height), (800, 400));
    assert!(result.resized);
    assert!(result.changed);
    assert!(result.final_bytes <= DEFAULT_READ_BYTE_BUDGET);
    let decoded = ::image::load_from_memory(&result.bytes).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (200, 100));
}

#[test]
fn region_crop_supports_fidelity_and_downscaling() {
    let image = ::image::RgbaImage::from_fn(400, 200, |x, _| {
        if x < 200 {
            ::image::Rgba([220, 20, 20, 255])
        } else {
            ::image::Rgba([20, 20, 220, 255])
        }
    });
    let bytes = encode_png(&image);
    let region = Region {
        x: 200,
        y: 0,
        width: 100,
        height: 200,
    };
    let crop = process_image(
        &bytes,
        "image/png",
        &ImageReadOptions {
            region: Some(region),
            full_resolution: true,
            ..options()
        },
    )
    .unwrap();
    assert_eq!(crop.delivery, Delivery::Crop);
    assert_eq!(crop.region, Some(region));
    assert_eq!((crop.width, crop.height), (100, 200));
    assert!(!crop.resized);
    let decoded = ::image::load_from_memory(&crop.bytes).unwrap().to_rgba8();
    assert_eq!(decoded.get_pixel(0, 0), &::image::Rgba([20, 20, 220, 255]));

    let scaled = process_image(
        &bytes,
        "image/png",
        &ImageReadOptions {
            max_edge_px: 50,
            region: Some(region),
            ..options()
        },
    )
    .unwrap();
    assert_eq!(scaled.delivery, Delivery::Crop);
    assert!(scaled.resized);
    assert_eq!((scaled.width, scaled.height), (25, 50));

    let full = process_image(
        &bytes,
        "image/png",
        &ImageReadOptions {
            full_resolution: true,
            ..options()
        },
    )
    .unwrap();
    assert_eq!(full.delivery, Delivery::Full);
    assert_eq!(full.bytes, bytes);

    let outside = process_image(
        &bytes,
        "image/png",
        &ImageReadOptions {
            region: Some(Region {
                x: 500,
                y: 0,
                width: 10,
                height: 10,
            }),
            ..options()
        },
    )
    .unwrap_err();
    assert!(matches!(outside, MediaError::OutOfBounds { .. }));
}

#[test]
fn budget_failure_is_typed_and_tells_model_to_make_smaller_copy() {
    // Deterministic high-entropy noise that cannot fit a tiny budget.
    let image = ::image::RgbaImage::from_fn(300, 300, |x, y| {
        let seed = (x as u64)
            .wrapping_mul(6364136223846793005)
            .wrapping_add(y as u64)
            .wrapping_mul(1442695040888963407);
        ::image::Rgba([
            (seed >> 16) as u8,
            (seed >> 24) as u8,
            (seed >> 32) as u8,
            255,
        ])
    });
    let bytes = encode_png(&image);
    let error = process_image(
        &bytes,
        "image/png",
        &ImageReadOptions {
            read_byte_budget: 1024,
            ..options()
        },
    )
    .unwrap_err();
    assert!(matches!(error, MediaError::Budget { .. }), "{error:?}");
    let message = error.render("noise.png");
    assert!(message.contains("smaller copy"), "{message}");
    assert!(
        message.contains("Do not retry the same file unchanged"),
        "{message}"
    );
}

#[test]
fn corrupt_empty_and_unsupported_inputs_are_typed() {
    assert_eq!(
        process_image(&[], "image/png", &options()).unwrap_err(),
        MediaError::Empty
    );
    let corrupt = process_image(b"not an image at all", "image/png", &options()).unwrap_err();
    assert!(matches!(corrupt, MediaError::Decode { .. }), "{corrupt:?}");
    let unsupported = process_image(b"anything", "image/avif", &options()).unwrap_err();
    assert_eq!(
        unsupported,
        MediaError::UnsupportedFormat {
            mime: "image/avif".into()
        }
    );
    assert!(
        unsupported
            .render("x.avif")
            .contains("Convert it to PNG or JPEG")
    );

    let too_large = MediaError::TooLarge {
        size: MAX_MEDIA_BYTES + 1,
        limit: MAX_MEDIA_BYTES,
    };
    assert!(too_large.render("big.png").contains("100MB"));
    let decode_large = MediaError::DecodeTooLarge {
        bytes: MAX_IMAGE_DECODE_BYTES + 1,
        limit: MAX_IMAGE_DECODE_BYTES,
    };
    assert!(
        decode_large
            .render("huge.png")
            .contains("safe decode limit")
    );
}

#[test]
fn detects_types_and_reports_video_extraction_unavailable() {
    assert_eq!(
        detect_file_type(
            std::path::Path::new("a.png"),
            &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]
        ),
        DetectedType::Image { mime: "image/png" }
    );
    assert_eq!(
        detect_file_type(std::path::Path::new("a.jpg"), &[0xff, 0xd8, 0xff, 0xe0]),
        DetectedType::Image { mime: "image/jpeg" }
    );
    assert_eq!(
        detect_file_type(std::path::Path::new("a.webp"), &webp_bytes()),
        DetectedType::Image { mime: "image/webp" }
    );
    assert_eq!(
        detect_file_type(std::path::Path::new("a.mp4"), b"\0\0\0\x18ftypisom\0\0\0\0"),
        DetectedType::Video { mime: "video/mp4" }
    );
    assert_eq!(
        detect_file_type(std::path::Path::new("notes.txt"), b"hello world\n"),
        DetectedType::Text
    );
    assert_eq!(
        detect_file_type(std::path::Path::new("a.bmp"), b"BM\0\0\0\0"),
        DetectedType::Image { mime: "image/bmp" }
    );
    assert_eq!(
        detect_file_type(std::path::Path::new("data.bin"), &[0, 1, 2, 3]),
        DetectedType::Unknown
    );

    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("clip.mp4");
    std::fs::write(&video, b"\0\0\0\x18ftypisom").unwrap();
    let error = extract_video_frame_with("omnicode-missing-ffmpeg-xyz", &video).unwrap_err();
    assert!(matches!(error, MediaError::VideoFrameExtract { .. }));
    let message = error.render("clip.mp4");
    assert!(
        message.contains("Video frame extraction is unavailable"),
        "{message}"
    );
}

#[test]
fn failed_crop_budget_and_full_resolution_limits_are_typed() {
    let noise = ::image::RgbaImage::from_fn(200, 200, |x, y| {
        let seed = (x as u64)
            .wrapping_mul(6364136223846793005)
            .wrapping_add(y as u64)
            .wrapping_mul(1442695040888963407);
        ::image::Rgba([
            (seed >> 12) as u8,
            (seed >> 20) as u8,
            (seed >> 28) as u8,
            255,
        ])
    });
    let bytes = encode_png(&noise);
    let region_error = process_image(
        &bytes,
        "image/png",
        &ImageReadOptions {
            region: Some(Region {
                x: 0,
                y: 0,
                width: 200,
                height: 200,
            }),
            full_resolution: true,
            inline_byte_budget: 64,
            ..options()
        },
    )
    .unwrap_err();
    assert!(matches!(region_error, MediaError::RegionBudget { .. }));

    let full_error = process_image(
        &bytes,
        "image/png",
        &ImageReadOptions {
            full_resolution: true,
            inline_byte_budget: 64,
            ..options()
        },
    )
    .unwrap_err();
    assert!(matches!(
        full_error,
        MediaError::FullResolutionTooLarge { .. }
    ));
    // Keep the image crate in scope for fixture helpers.
    let _ = Cursor::new(&bytes);
}
