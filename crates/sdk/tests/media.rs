//! SDK media tests (spec 0023c): `ReadMediaFile` through the SDK media port,
//! CAS blob storage, resize/region/full_resolution, typed errors, 100MB cap
//! and model capability gating.

use std::io::Write;

use omnicode_sdk::Harness;
use omnicode_sdk::media_runtime::{
    capabilities_for, filter_registry_for_media, media_port, media_tool_enabled,
};
use omnicode_sdk::tools::{Tool, ToolContext};
use omnicode_tools::MediaRequest;
use serde_json::json;

fn gradient_png(width: u32, height: u32) -> Vec<u8> {
    let image = ::image::RgbaImage::from_fn(width, height, |x, y| {
        ::image::Rgba([(x % 256) as u8, (y % 256) as u8, 180, 255])
    });
    let mut buffer = Vec::new();
    {
        use ::image::ImageEncoder;
        ::image::codecs::png::PngEncoder::new(&mut buffer)
            .write_image(
                image.as_raw(),
                width,
                height,
                ::image::ExtendedColorType::Rgba8,
            )
            .unwrap();
    }
    buffer
}

fn ctx_with_media(
    work: &std::path::Path,
    handle: &omnicode_sdk::SessionHandle,
    image_in: bool,
    video_in: bool,
) -> ToolContext {
    let mut ctx = ToolContext::new(work).with_media_port(media_port(handle));
    ctx.facts.insert("model_image_in".into(), json!(image_in));
    ctx.facts.insert("model_video_in".into(), json!(video_in));
    ctx
}

fn read_tool() -> std::sync::Arc<dyn Tool> {
    let registry = omnicode_sdk::tools::builtins::registry();
    registry
        .resolve("ReadMediaFile")
        .expect("ReadMediaFile registered")
        .tool
        .clone()
}

#[test]
fn read_media_file_resizes_crops_stores_blob_and_dedupes() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(
        home.join("config.toml"),
        "[image]\nmax_edge_px = 100\nread_byte_budget = 262144\n",
    )
    .unwrap_or_else(|_| {
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(
            home.join("config.toml"),
            "[image]\nmax_edge_px = 100\nread_byte_budget = 262144\n",
        )
        .unwrap();
    });
    let harness = Harness::open(&home).unwrap();
    let handle = harness.create_session("Media").unwrap();
    let image_path = work.join("big.png");
    std::fs::write(&image_path, gradient_png(400, 200)).unwrap();
    std::fs::write(work.join("small.png"), gradient_png(8, 8)).unwrap();
    let tool = read_tool();
    let ctx = ctx_with_media(&work, &handle, true, false);

    let result = omnicode_sdk::runtime::block_on(async {
        tool.execute(json!({"path": "big.png"}), &ctx).await
    });
    assert!(!result.is_error, "{}", result.content);
    let metadata = result.metadata.clone().unwrap();
    assert_eq!(metadata["kind"], "image");
    assert_eq!(metadata["mime"], "image/png");
    assert_eq!(metadata["width"], 100);
    assert_eq!(metadata["height"], 50);
    assert_eq!(metadata["original_width"], 400);
    assert_eq!(metadata["original_height"], 200);
    assert_eq!(metadata["delivery"], "downsampled");
    assert_eq!(metadata["resized"], true);
    assert_eq!(metadata["changed"], true);
    assert!(result.content.contains("downsampled to 100x50 pixels"));
    assert!(result.content.contains("region parameter"));
    let hash = metadata["blob_hash"].as_str().unwrap().to_string();
    let blob_path = home.join("blobs").join(&hash);
    assert!(
        blob_path.exists(),
        "processed bytes stored in CAS blob store"
    );
    let blob = std::fs::read(&blob_path).unwrap();
    let decoded = ::image::load_from_memory(&blob).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (100, 50));

    // Identical input dedupes to the same CAS blob.
    let again = omnicode_sdk::runtime::block_on(async {
        tool.execute(json!({"path": "big.png"}), &ctx).await
    });
    assert_eq!(again.metadata.unwrap()["blob_hash"], hash);

    // Region crop reads original-image pixels and reports the applied region.
    let crop = omnicode_sdk::runtime::block_on(async {
        tool.execute(
            json!({"path": "big.png", "region": {"x": 10, "y": 5, "width": 50, "height": 40}}),
            &ctx,
        )
        .await
    });
    assert!(!crop.is_error, "{}", crop.content);
    let crop_meta = crop.metadata.unwrap();
    assert_eq!(crop_meta["delivery"], "crop");
    assert_eq!(crop_meta["width"], 50);
    assert_eq!(crop_meta["height"], 40);
    assert_eq!(crop_meta["region"]["x"], 10);
    assert_eq!(crop_meta["region"]["y"], 5);
    assert_eq!(crop_meta["resized"], false);
    assert!(
        crop.content
            .contains("Showing region (x=10, y=5, width=50, height=40)")
    );

    // full_resolution returns native pixels unchanged.
    let full = omnicode_sdk::runtime::block_on(async {
        tool.execute(json!({"path": "small.png", "full_resolution": true}), &ctx)
            .await
    });
    assert!(!full.is_error, "{}", full.content);
    let full_meta = full.metadata.unwrap();
    assert_eq!(full_meta["delivery"], "full");
    assert_eq!(full_meta["width"], 8);
    assert_eq!(full_meta["height"], 8);
    assert!(full.content.contains("native resolution"));
}

#[test]
fn read_media_file_reports_typed_errors_and_100mb_cap() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let harness = Harness::open(&home).unwrap();
    let handle = harness.create_session("Media Errors").unwrap();
    let tool = read_tool();
    let ctx = ctx_with_media(&work, &handle, true, false);

    std::fs::write(work.join("notes.txt"), "hello text").unwrap();
    let text = omnicode_sdk::runtime::block_on(async {
        tool.execute(json!({"path": "notes.txt"}), &ctx).await
    });
    assert!(text.is_error);
    assert!(
        text.content.contains("Use Read to read text files"),
        "{}",
        text.content
    );

    std::fs::write(work.join("corrupt.png"), b"not an image").unwrap();
    let corrupt = omnicode_sdk::runtime::block_on(async {
        tool.execute(json!({"path": "corrupt.png"}), &ctx).await
    });
    assert!(corrupt.is_error);
    assert!(
        corrupt.content.contains("could not be decoded"),
        "{}",
        corrupt.content
    );

    let bad_region = omnicode_sdk::runtime::block_on(async {
        tool.execute(
            json!({"path": "corrupt.png", "region": {"x": 0, "y": 0, "width": 0, "height": 4}}),
            &ctx,
        )
        .await
    });
    assert!(bad_region.is_error);
    assert!(
        bad_region.content.contains("region.width"),
        "{}",
        bad_region.content
    );

    let mut no_caps = ToolContext::new(&work).with_media_port(media_port(&handle));
    no_caps.facts.insert("model_image_in".into(), json!(false));
    let gated = omnicode_sdk::runtime::block_on(async {
        tool.execute(json!({"path": "corrupt.png"}), &no_caps).await
    });
    assert!(gated.is_error);
    assert!(
        gated
            .content
            .contains("does not support image or video input")
    );

    std::fs::write(work.join("clip.mp4"), b"\0\0\0\x18ftypisom").unwrap();
    let video = omnicode_sdk::runtime::block_on(async {
        tool.execute(json!({"path": "clip.mp4"}), &ctx).await
    });
    assert!(video.is_error);
    assert!(
        video.content.contains("does not support video input"),
        "{}",
        video.content
    );

    // 100 MB cap is enforced from metadata without reading the file.
    let huge = work.join("huge.png");
    {
        let mut file = std::fs::File::create(&huge).unwrap();
        file.set_len(omnicode_tools::builtins::media::MAX_MEDIA_BYTES + 1)
            .unwrap();
        file.flush().unwrap();
    }
    let oversized = omnicode_sdk::runtime::block_on(async {
        tool.execute(json!({"path": "huge.png"}), &ctx).await
    });
    assert!(oversized.is_error);
    assert!(
        oversized.content.contains("exceeds the maximum 100MB"),
        "{}",
        oversized.content
    );
}

#[test]
fn media_capability_metadata_gating_and_port_requests() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(home.join("cache")).unwrap();
    let claude = capabilities_for(&home, "local", "claude-sonnet-4-5");
    assert!(claude.image_in && !claude.video_in);
    let text_only = capabilities_for(&home, "local", "text-only");
    assert!(!text_only.any());
    let gemini = capabilities_for(&home, "google", "gemini-2.5-pro");
    assert!(gemini.image_in && gemini.video_in);

    // Optional metadata cache overrides the static family metadata.
    std::fs::write(
        home.join("cache").join("models-dev-capabilities.json"),
        r#"{"local": {"custom-media": {"image_in": false, "video_in": true}}}"#,
    )
    .unwrap();
    let custom = capabilities_for(&home, "local", "custom-media");
    assert!(!custom.image_in && custom.video_in);

    // Registry gating removes ReadMediaFile only when no media input exists.
    let mut registry = omnicode_sdk::tools::builtins::registry();
    filter_registry_for_media(&mut registry, text_only);
    assert!(registry.resolve("ReadMediaFile").is_none());
    let mut registry = omnicode_sdk::tools::builtins::registry();
    filter_registry_for_media(&mut registry, claude);
    assert!(registry.resolve("ReadMediaFile").is_some());
    assert!(!media_tool_enabled(text_only));
    assert!(media_tool_enabled(claude));

    // Capability-specific port checks happen on detected media kind.
    let harness = Harness::open(&home).unwrap();
    let handle = harness.create_session("Port").unwrap();
    let work = dir.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    let image = work.join("tiny.png");
    std::fs::write(&image, gradient_png(4, 4)).unwrap();
    let port = media_port(&handle);
    let error = port
        .read(MediaRequest {
            path: image.display().to_string(),
            image_in: false,
            video_in: true,
            ..Default::default()
        })
        .unwrap_err();
    assert!(error.contains("does not support image input"), "{error}");
    let response = port
        .read(MediaRequest {
            path: image.display().to_string(),
            image_in: true,
            video_in: false,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(response.kind, "image");
    assert_eq!(response.mime, "image/png");
    assert!(!response.blob_hash.is_empty());
}
