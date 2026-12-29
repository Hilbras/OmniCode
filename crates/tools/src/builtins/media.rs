//! `ReadMediaFile` — read an image or video file through the host media port
//! (spec 0023c). Images are decoded, downscaled/cropped and compressed within
//! configured limits; the processed payload is stored in the CAS blob store.
//! Availability depends on the current model's `image_in` / `video_in`
//! capability metadata.

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{
    SideEffect, Tool, ToolAccess, ToolAccesses, ToolContext, ToolMeta, ToolResult,
};
use crate::media_port::{MediaRegion, MediaRequest, MediaResponse};
use crate::registry::Registry;

/// Maximum media file size (100 MB).
pub const MAX_MEDIA_MEGABYTES: u64 = 100;
/// Maximum media file size in bytes.
pub const MAX_MEDIA_BYTES: u64 = MAX_MEDIA_MEGABYTES * 1024 * 1024;

pub const DESCRIPTION: &str = "Read an image or video file for the current model. Images (PNG, \
JPEG, WebP and GIF first frame) are decoded and, by default, downsampled to the configured longest \
edge and compressed to the per-image byte budget; pass region to view a crop in original-image \
pixel coordinates (optionally with full_resolution for native fidelity), or full_resolution to \
view the whole image without downscaling. Videos are limited to 100 MB and yield their first \
frame when frame extraction is available. Files larger than 100 MB are refused. Availability \
depends on the current model's vision capabilities (image_in / video_in).";

pub struct ReadMediaFileTool {
    meta: ToolMeta,
}

impl ReadMediaFileTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "ReadMediaFile",
            DESCRIPTION,
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Path to an image or video file (relative to cwd or absolute). Directories and text files are not supported."},
                    "region": {
                        "type": "object",
                        "description": "Images only: view this rectangle in original-image pixel coordinates. A region within limits is delivered at full fidelity unless downscaling is needed.",
                        "properties": {
                            "x": {"type": "integer", "minimum": 0},
                            "y": {"type": "integer", "minimum": 0},
                            "width": {"type": "integer", "minimum": 1},
                            "height": {"type": "integer", "minimum": 1}
                        },
                        "required": ["x", "y", "width", "height"]
                    },
                    "full_resolution": {"type": "boolean", "description": "Images only: skip default downscaling and view at native resolution; fails with an explicit error when the payload exceeds the per-image byte budget."}
                },
                "required": ["path"]
            }),
        );
        meta.aliases = vec!["read_media_file".into(), "read_media".into()];
        meta.read_only = true;
        meta.concurrent_safe = true;
        meta.side_effect = SideEffect::None;
        meta.max_output_bytes = Some(64 * 1024);
        Self { meta }
    }
}

impl Default for ReadMediaFileTool {
    fn default() -> Self {
        Self::new()
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(ReadMediaFileTool::new()));
}

#[async_trait]
impl Tool for ReadMediaFileTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    fn accesses(&self, args: &Value) -> ToolAccesses {
        args.get("path")
            .and_then(Value::as_str)
            .map(|path| vec![ToolAccess::read(path)])
            .unwrap_or_default()
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(raw) = args.get("path").and_then(Value::as_str) else {
            return ToolResult::err("missing 'path'");
        };
        let raw = raw.trim();
        if raw.is_empty() {
            return ToolResult::err("File path cannot be empty.");
        }
        let path = match ctx.guard_path(raw) {
            Ok(path) => path,
            Err(error) => return ToolResult::err(error),
        };
        if ctx.path_policy.is_none()
            && let Some(refusal) = crate::sensitive::sensitive_refusal(raw, &path)
        {
            return ToolResult::err(refusal);
        }
        let meta = match std::fs::metadata(&path) {
            Ok(meta) => meta,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return ToolResult::err(format!("\"{raw}\" does not exist."));
            }
            Err(error) => {
                return ToolResult::err(format!("cannot read {}: {error}", path.display()));
            }
        };
        if !meta.is_file() {
            return ToolResult::err(format!("\"{raw}\" is not a file."));
        }
        if meta.len() == 0 {
            return ToolResult::err(format!("\"{raw}\" is empty."));
        }
        if meta.len() > MAX_MEDIA_BYTES {
            return ToolResult::err(format!(
                "\"{raw}\" is {} bytes, which exceeds the maximum {MAX_MEDIA_MEGABYTES}MB for media files.",
                meta.len()
            ));
        }
        let region = match parse_region(args.get("region")) {
            Ok(region) => region,
            Err(message) => return ToolResult::err(message),
        };
        let full_resolution = match args.get("full_resolution") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(value)) => *value,
            Some(_) => return ToolResult::err("full_resolution must be a boolean."),
        };
        let image_in = fact_bool(ctx, "model_image_in");
        let video_in = fact_bool(ctx, "model_video_in");
        if !image_in && !video_in {
            return ToolResult::err(
                "The current model does not support image or video input. Tell the user to use a model with image or video input capability.",
            );
        }
        let Some(port) = ctx.media_port.clone() else {
            return ToolResult::err("media reading is not available for this session");
        };
        let request = MediaRequest {
            path: path.display().to_string(),
            region,
            full_resolution,
            image_in,
            video_in,
        };
        let response = match port.read(request) {
            Ok(response) => response,
            Err(message) => return ToolResult::err(message),
        };
        let content = render_note(&response);
        ToolResult::ok(content).with_metadata(metadata(&response))
    }
}

fn fact_bool(ctx: &ToolContext, key: &str) -> bool {
    ctx.facts.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn parse_region(raw: Option<&Value>) -> Result<Option<MediaRegion>, String> {
    let Some(value) = raw else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let Some(map) = value.as_object() else {
        return Err("region must be an object with x, y, width, height.".to_string());
    };
    let x = region_field(map.get("x"), "x", 0)?;
    let y = region_field(map.get("y"), "y", 0)?;
    let width = region_field(map.get("width"), "width", 1)?;
    let height = region_field(map.get("height"), "height", 1)?;
    Ok(Some(MediaRegion {
        x,
        y,
        width,
        height,
    }))
}

fn region_field(value: Option<&Value>, name: &str, minimum: u32) -> Result<u32, String> {
    let Some(value) = value else {
        return Err(format!("region.{name} is required."));
    };
    let Some(number) = value.as_i64() else {
        return Err(format!("region.{name} must be an integer."));
    };
    if number < i64::from(minimum) || number > i64::from(u32::MAX) {
        return Err(format!(
            "region.{name} must be an integer >= {minimum} and <= {}.",
            u32::MAX
        ));
    }
    Ok(number as u32)
}

fn render_note(response: &MediaResponse) -> String {
    let mut parts: Vec<String> = Vec::new();
    let kind = if response.kind == "video_frame" {
        "video frame"
    } else {
        response.kind.as_str()
    };
    parts.push(format!("Read {kind} file."));
    parts.push(format!("Mime type: {}.", response.mime));
    parts.push(format!("Size: {} bytes.", response.original_bytes));
    if response.kind == "image" || response.kind == "video_frame" {
        parts.push(format!(
            "Original dimensions: {}x{} pixels.",
            response.original_width, response.original_height
        ));
    }
    match response.delivery.as_str() {
        "downsampled" => {
            parts.push(format!(
                "The image was downsampled to {}x{} pixels ({}, {} bytes) to fit model limits; fine detail may be lost.",
                response.width, response.height, response.mime, response.bytes
            ));
            parts.push(
                "To inspect fine detail, call ReadMediaFile again with the region parameter \
                 (original-image pixel coordinates) to view a crop at full fidelity."
                    .to_string(),
            );
        }
        "crop" => {
            let region = response.region.unwrap_or(MediaRegion {
                x: 0,
                y: 0,
                width: response.width,
                height: response.height,
            });
            let sizing = if response.resized {
                format!(
                    "downsampled to {}x{} pixels",
                    response.width, response.height
                )
            } else {
                "at native resolution".to_string()
            };
            parts.push(format!(
                "Showing region (x={}, y={}, width={}, height={}) of the original image {sizing}.",
                region.x, region.y, region.width, region.height
            ));
            parts.push(format!(
                "To output coordinates in original-image pixels, locate them within this crop \
                 and add the region offset (x={}, y={}).",
                region.x, region.y
            ));
        }
        "full" => parts.push("Shown at native resolution; no downscaling applied.".to_string()),
        "frame" => parts.push(format!(
            "Showing the first video frame at {}x{} pixels.",
            response.width, response.height
        )),
        _ => {
            if response.changed {
                parts.push(format!(
                    "Delivered image: {}x{} pixels ({} bytes).",
                    response.width, response.height, response.bytes
                ));
            }
        }
    }
    if response.kind == "image" && response.delivery != "crop" {
        parts.push(
            "If you need to output coordinates, output relative coordinates first and compute \
             absolute coordinates using the original image size."
                .to_string(),
        );
    }
    parts.push(format!(
        "Stored processed payload in the content-addressed blob store: {}.",
        response.blob_hash
    ));
    parts.push(
        "If you generate or edit images or videos via commands or scripts, read the result back \
         immediately before continuing."
            .to_string(),
    );
    format!("<system>{}</system>", parts.join(" "))
}

fn metadata(response: &MediaResponse) -> Value {
    let mut value = json!({
        "kind": response.kind,
        "mime": response.mime,
        "width": response.width,
        "height": response.height,
        "original_width": response.original_width,
        "original_height": response.original_height,
        "bytes": response.bytes,
        "original_bytes": response.original_bytes,
        "blob_hash": response.blob_hash,
        "delivery": response.delivery,
        "resized": response.resized,
        "changed": response.changed,
    });
    if let Some(region) = response.region {
        value["region"] = json!({
            "x": region.x,
            "y": region.y,
            "width": region.width,
            "height": region.height,
        });
    }
    value
}
