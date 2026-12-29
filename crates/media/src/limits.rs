//! Pinned media limits (image edge/byte budgets, decode guards and media
//! file caps).

/// Longest-edge ceiling for default image reads.
pub const MAX_IMAGE_EDGE_PX: u32 = 2000;
/// Per-image byte budget for default `ReadMediaFile` reads (256 KiB).
pub const DEFAULT_READ_BYTE_BUDGET: usize = 256 * 1024;
/// Inline budget for region/full-resolution read-backs (3.75 MiB).
pub const DEFAULT_INLINE_IMAGE_BYTE_BUDGET: usize = 3_932_160;
/// Maximum source bytes decoded for region/full-resolution reads (64 MiB).
pub const MAX_IMAGE_DECODE_BYTES: usize = 64 * 1024 * 1024;
/// Maximum decoded pixels accepted (100 megapixels).
pub const MAX_DECODE_PIXELS: u64 = 100_000_000;
/// Maximum media file size (100 MiB).
pub const MAX_MEDIA_BYTES: u64 = 100 * 1024 * 1024;
/// Maximum media file size in whole megabytes (for messages).
pub const MAX_MEDIA_MEGABYTES: u64 = 100;
/// Bytes inspected for magic-based type detection.
pub const MEDIA_SNIFF_BYTES: usize = 512;
/// JPEG quality ladder used while fitting a byte budget.
pub const JPEG_QUALITY_STEPS: [u8; 4] = [80, 60, 40, 20];
/// Fallback longest edges tried while fitting a byte budget.
pub const FALLBACK_EDGES_PX: [u32; 6] = [2000, 1000, 768, 512, 384, 256];
/// Lossless PNG scaling stops at this edge; smaller sizes use JPEG.
pub const PNG_RESCALE_FLOOR_PX: u32 = 1000;
/// Quality used for full-resolution JPEG crops.
pub const JPEG_FULL_RESOLUTION_QUALITY: u8 = 90;
/// Maximum bytes accepted from video frame extraction.
pub const MAX_VIDEO_FRAME_BYTES: usize = 64 * 1024 * 1024;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_limits_are_pinned() {
        assert_eq!(MAX_IMAGE_EDGE_PX, 2000);
        assert_eq!(DEFAULT_READ_BYTE_BUDGET, 262_144);
        assert_eq!(MAX_MEDIA_MEGABYTES, 100);
        assert_eq!(MAX_MEDIA_BYTES, 100 * 1024 * 1024);
        assert_eq!(MAX_IMAGE_DECODE_BYTES, 64 * 1024 * 1024);
        const { assert!(PNG_RESCALE_FLOOR_PX <= MAX_IMAGE_EDGE_PX) };
        assert_eq!(JPEG_QUALITY_STEPS[0], 80);
        assert_eq!(FALLBACK_EDGES_PX[5], 256);
    }
}
