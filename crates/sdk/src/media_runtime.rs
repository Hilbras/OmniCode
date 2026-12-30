//! SDK media wiring (spec 0023c): model capability metadata lookup, the
//! `MediaPort` implementation backed by `omnicode-media` and the shared CAS
//! blob store, and capability registry gating.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use omnicode_config::Config;
use omnicode_kernel::cas::BlobStore;
use omnicode_media::{
    DEFAULT_INLINE_IMAGE_BYTE_BUDGET, DetectedType, ImageReadOptions, MAX_MEDIA_BYTES,
    MEDIA_SNIFF_BYTES, MediaError, Region, detect_file_type, extract_video_frame, process_image,
};
use omnicode_providers::ModelCapability;
use omnicode_tools::{MediaPort, MediaRegion, MediaRequest, MediaResponse};

use crate::session::SessionHandle;

/// Resolve media input capabilities from model metadata: an optional
/// `<home>/cache/models-dev-capabilities.json` metadata cache first, then the
/// built-in model-family metadata in `omnicode-providers`.
pub fn capabilities_for(home: &Path, provider: &str, model: &str) -> ModelCapability {
    let config = omnicode_config::read_file(&home.join("config.toml"))
        .ok()
        .flatten()
        .unwrap_or_default();
    crate::model_metadata::resolve_for(&config, home, provider, model).capabilities
}

pub(crate) fn cached_media_capability(
    home: &Path,
    provider: &str,
    model: &str,
) -> Option<ModelCapability> {
    let path = home.join("cache").join("models-dev-capabilities.json");
    let text = std::fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let map = value.as_object()?;
    let provider = provider.trim();
    let model = model.trim();
    if model.is_empty() {
        return None;
    }
    if let Some(provider_map) = map.get(provider).and_then(|entry| entry.as_object())
        && let Some(capability) = lookup_model(provider_map, provider, model)
    {
        return Some(capability);
    }
    for provider_map in map.values() {
        if let Some(provider_map) = provider_map.as_object()
            && let Some(capability) = lookup_model(provider_map, provider, model)
        {
            return Some(capability);
        }
    }
    None
}

fn lookup_model(
    provider_map: &serde_json::Map<String, serde_json::Value>,
    provider: &str,
    model: &str,
) -> Option<ModelCapability> {
    let base = model.split(':').next().unwrap_or(model);
    let without_provider = model
        .strip_prefix(&format!("{provider}/"))
        .or_else(|| model.strip_prefix(&format!("{provider}-")))
        .unwrap_or(model);
    let entry = provider_map
        .get(model)
        .or_else(|| provider_map.get(base))
        .or_else(|| provider_map.get(without_provider))
        .or_else(|| {
            provider_map
                .iter()
                .find(|(key, _)| key.ends_with(&format!("/{model}")) || key.contains(base))
                .map(|(_, value)| value)
        })?;
    let object = entry.as_object()?;
    Some(ModelCapability {
        image_in: object
            .get("image_in")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        video_in: object
            .get("video_in")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
    })
}

/// Build the host `MediaPort` for one session (shares `<home>/blobs` CAS).
pub fn media_port(handle: &SessionHandle) -> Arc<dyn MediaPort> {
    Arc::new(SessionMediaPort {
        home: handle.home().to_path_buf(),
    })
}

struct SessionMediaPort {
    home: PathBuf,
}

impl MediaPort for SessionMediaPort {
    fn read_media(&self, path: &str) -> Result<String, String> {
        let response = self.read(MediaRequest {
            path: path.to_string(),
            image_in: true,
            video_in: true,
            ..Default::default()
        })?;
        Ok(format!(
            "Read {} file: {}x{} {}, {} bytes, blob {}",
            response.kind,
            response.width,
            response.height,
            response.mime,
            response.bytes,
            response.blob_hash
        ))
    }

    fn read(&self, request: MediaRequest) -> Result<MediaResponse, String> {
        let path_string = request.path.clone();
        let path = PathBuf::from(&request.path);
        let config = omnicode_config::read_file(&self.home.join("config.toml"))
            .map_err(|error| format!("could not read config: {error}"))?
            .unwrap_or_default();
        let image_config = config.image.resolve();
        let metadata = std::fs::metadata(&path)
            .map_err(|error| MediaError::Io(error.to_string()).render(&path_string))?;
        if !metadata.is_file() {
            return Err(format!("\"{path_string}\" is not a file."));
        }
        if metadata.len() == 0 {
            return Err(MediaError::Empty.render(&path_string));
        }
        if metadata.len() > MAX_MEDIA_BYTES {
            return Err(MediaError::TooLarge {
                size: metadata.len(),
                limit: MAX_MEDIA_BYTES,
            }
            .render(&path_string));
        }
        let detected = detect_file_type(&path, &read_header(&path, &path_string)?);
        match detected {
            DetectedType::Text => Err(format!(
                "\"{path_string}\" is a text file. Use Read to read text files."
            )),
            DetectedType::Unknown => Err(format!(
                "\"{path_string}\" is not a supported image or video file. Use Read for text files, or Bash or an MCP tool for other binary formats."
            )),
            DetectedType::Image { mime } => self.read_image(
                &request,
                &path,
                &path_string,
                mime,
                metadata.len(),
                image_config,
            ),
            DetectedType::Video { .. } => {
                self.read_video(&request, &path, &path_string, metadata.len(), image_config)
            }
        }
    }
}

impl SessionMediaPort {
    #[allow(clippy::too_many_arguments)]
    fn read_image(
        &self,
        request: &MediaRequest,
        path: &Path,
        path_string: &str,
        mime: &str,
        original_bytes: u64,
        image_config: omnicode_config::ResolvedImageConfig,
    ) -> Result<MediaResponse, String> {
        if !request.image_in {
            return Err(
                "The current model does not support image input. Tell the user to use a model with image input capability."
                    .to_string(),
            );
        }
        let bytes = std::fs::read(path)
            .map_err(|error| MediaError::Io(error.to_string()).render(path_string))?;
        let options = ImageReadOptions {
            max_edge_px: image_config.max_edge_px,
            read_byte_budget: image_config.read_byte_budget,
            inline_byte_budget: DEFAULT_INLINE_IMAGE_BYTE_BUDGET,
            region: request.region.map(view_to_region),
            full_resolution: request.full_resolution,
        };
        let processed =
            process_image(&bytes, mime, &options).map_err(|error| error.render(path_string))?;
        let blob_hash = store_blob(&self.home, &processed.bytes)?;
        Ok(MediaResponse {
            kind: "image".to_string(),
            mime: processed.mime.to_string(),
            width: processed.width,
            height: processed.height,
            original_width: processed.original_width,
            original_height: processed.original_height,
            original_bytes,
            bytes: processed.final_bytes,
            blob_hash,
            delivery: processed.delivery.as_str().to_string(),
            region: processed.region.map(region_to_view),
            resized: processed.resized,
            changed: processed.changed,
        })
    }

    fn read_video(
        &self,
        request: &MediaRequest,
        path: &Path,
        path_string: &str,
        original_bytes: u64,
        image_config: omnicode_config::ResolvedImageConfig,
    ) -> Result<MediaResponse, String> {
        if !request.video_in {
            return Err(
                "The current model does not support video input. Tell the user to use a model with video input capability."
                    .to_string(),
            );
        }
        if request.region.is_some() || request.full_resolution {
            return Err("region and full_resolution apply only to image files.".to_string());
        }
        let frame = extract_video_frame(path).map_err(|error| error.render(path_string))?;
        let options = ImageReadOptions {
            max_edge_px: image_config.max_edge_px,
            read_byte_budget: image_config.read_byte_budget,
            ..ImageReadOptions::default()
        };
        let processed = process_image(&frame, "image/png", &options)
            .map_err(|error| error.render(path_string))?;
        let blob_hash = store_blob(&self.home, &processed.bytes)?;
        Ok(MediaResponse {
            kind: "video_frame".to_string(),
            mime: processed.mime.to_string(),
            width: processed.width,
            height: processed.height,
            original_width: processed.width,
            original_height: processed.height,
            original_bytes,
            bytes: processed.final_bytes,
            blob_hash,
            delivery: "frame".to_string(),
            region: None,
            resized: processed.resized,
            changed: true,
        })
    }
}

fn read_header(path: &Path, path_string: &str) -> Result<Vec<u8>, String> {
    let mut file = std::fs::File::open(path)
        .map_err(|error| MediaError::Io(error.to_string()).render(path_string))?;
    let mut buffer = vec![0u8; MEDIA_SNIFF_BYTES];
    let read = file
        .read(&mut buffer)
        .map_err(|error| MediaError::Io(error.to_string()).render(path_string))?;
    buffer.truncate(read);
    Ok(buffer)
}

fn store_blob(home: &Path, bytes: &[u8]) -> Result<String, String> {
    BlobStore::new(home.join("blobs"))
        .put(bytes)
        .map_err(|error| format!("blob store error: {error}"))
}

fn view_to_region(region: MediaRegion) -> Region {
    Region {
        x: region.x,
        y: region.y,
        width: region.width,
        height: region.height,
    }
}

fn region_to_view(region: Region) -> MediaRegion {
    MediaRegion {
        x: region.x,
        y: region.y,
        width: region.width,
        height: region.height,
    }
}

/// Whether `ReadMediaFile` should be listed for the given model capabilities.
pub fn media_tool_enabled(capability: ModelCapability) -> bool {
    capability.any()
}

/// Registry/list gating helper used by the turn executor and hosts.
pub fn filter_registry_for_media(
    registry: &mut omnicode_tools::registry::Registry,
    capability: ModelCapability,
) {
    if !media_tool_enabled(capability) {
        registry.remove("ReadMediaFile");
    }
}

/// Attach the media port and capability facts to an agent config and hide
/// `ReadMediaFile` from the registry when the model accepts neither images nor
/// video.
pub(crate) fn attach_turn(
    agent_config: &mut omnicode_agent::AgentConfig,
    registry: &mut omnicode_tools::registry::Registry,
    handle: &SessionHandle,
    runtime: &crate::runtime_config::ResolvedRuntime,
) {
    let capability = runtime.model_info.capabilities;
    agent_config.media_port = Some(media_port(handle));
    agent_config.extra_facts.insert(
        "model_image_in".into(),
        serde_json::json!(capability.image_in),
    );
    agent_config.extra_facts.insert(
        "model_video_in".into(),
        serde_json::json!(capability.video_in),
    );
    filter_registry_for_media(registry, capability);
}

/// Read `[image]` config for hosts (re-export convenience).
pub fn image_config(config: &Config) -> omnicode_config::ResolvedImageConfig {
    config.image.resolve()
}
