//! Model capability metadata (spec 0023c): which model families accept image
//! and video input. Used for `ReadMediaFile` availability and typed gating.

use serde::{Deserialize, Serialize};

/// Media input capabilities for one model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ModelCapability {
    pub image_in: bool,
    pub video_in: bool,
}

impl ModelCapability {
    pub const NONE: Self = Self {
        image_in: false,
        video_in: false,
    };

    pub const IMAGE: Self = Self {
        image_in: true,
        video_in: false,
    };

    pub const IMAGE_VIDEO: Self = Self {
        image_in: true,
        video_in: true,
    };

    pub fn any(self) -> bool {
        self.image_in || self.video_in
    }
}

/// Look up model capabilities from model metadata (family heuristics).
pub fn model_capability(_provider_id: &str, model_id: &str) -> ModelCapability {
    let lower = model_id.trim().to_ascii_lowercase();
    let base = lower.rsplit('/').next().unwrap_or(&lower);
    if base.contains("gemini") {
        return ModelCapability::IMAGE_VIDEO;
    }
    if base.contains("text-only") || base.contains("text only") || base.contains("embedding") {
        return ModelCapability::NONE;
    }
    const VISION_MARKERS: &[&str] = &[
        "claude-3",
        "claude-4",
        "claude-sonnet",
        "claude-opus",
        "claude-haiku",
        "gpt-4o",
        "gpt-4.1",
        "gpt-4.5",
        "gpt-5",
        "chatgpt-4o",
        "o3",
        "o4",
        "llava",
        "pixtral",
        "qwen-vl",
        "qwen2-vl",
        "qwen2.5-vl",
        "qwen3-vl",
        "internvl",
        "minicpm-v",
        "glm-4v",
        "phi-3.5-vision",
        "phi-4-multimodal",
        "llama-3.2-vision",
        "llama-4",
        "grok-2-vision",
        "grok-3",
        "grok-4",
    ];
    if VISION_MARKERS.iter().any(|marker| base.contains(marker)) {
        ModelCapability::IMAGE
    } else {
        ModelCapability::NONE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_model_families_have_media_capabilities() {
        assert_eq!(
            model_capability("anthropic", "claude-sonnet-4-5"),
            ModelCapability::IMAGE
        );
        assert_eq!(model_capability("openai", "gpt-5"), ModelCapability::IMAGE);
        assert_eq!(
            model_capability("google", "gemini-2.5-pro"),
            ModelCapability::IMAGE_VIDEO
        );
        assert_eq!(
            model_capability("local", "qwen2.5-vl-7b"),
            ModelCapability::IMAGE
        );
        assert_eq!(
            model_capability("local", "text-only-model"),
            ModelCapability::NONE
        );
        assert_eq!(
            model_capability("local", "llama-3.3-70b"),
            ModelCapability::NONE
        );
        assert!(!ModelCapability::NONE.any());
        assert!(ModelCapability::IMAGE_VIDEO.any());
    }
}
