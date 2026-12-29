//! Media host port (spec 0023c): request/response views and the `MediaPort`
//! trait implemented by the SDK with CAS blob storage. Re-exported from
//! `ports` and the crate root.

/// Crop rectangle in original-image pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MediaRegion {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// `ReadMediaFile` request passed to the host port.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MediaRequest {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<MediaRegion>,
    #[serde(default)]
    pub full_resolution: bool,
    #[serde(default)]
    pub image_in: bool,
    #[serde(default)]
    pub video_in: bool,
}

/// Host media response with processed metadata and CAS blob identity.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MediaResponse {
    /// `image` or `video_frame`.
    pub kind: String,
    pub mime: String,
    pub width: u32,
    pub height: u32,
    pub original_width: u32,
    pub original_height: u32,
    pub original_bytes: u64,
    pub bytes: usize,
    pub blob_hash: String,
    /// `untouched` | `downsampled` | `crop` | `full` | `frame`.
    pub delivery: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<MediaRegion>,
    #[serde(default)]
    pub resized: bool,
    #[serde(default)]
    pub changed: bool,
}

pub trait MediaPort: Send + Sync {
    /// Legacy simple read helper.
    fn read_media(&self, _path: &str) -> Result<String, String> {
        Err("media port unavailable".into())
    }

    /// Decode/process media and store the result in the CAS blob store.
    fn read(&self, _request: MediaRequest) -> Result<MediaResponse, String> {
        Err("media port unavailable".into())
    }
}
