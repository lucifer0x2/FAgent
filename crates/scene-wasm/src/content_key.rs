//! Per-frame content digests: the browser cache identity, independent of the project revision.
use crate::{SceneOptions, Snapshot, StorageError};
use fagent_scene_input::{check_viewport, frame_content_basis, ResolvedNodes};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::borrow::Borrow;

type Result<T> = std::result::Result<T, StorageError>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FrameKeyRequest {
    pub frame_id: String,
    pub width: f64,
    pub height: f64,
}

/// A digest, or the frame's own error; the caller computes such frames without a cache.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameKey {
    pub frame_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<StorageError>,
}

/// One snapshot parse; each frame checks its own ancestry and resolves only its own
/// closure (`ScopedSnapshot::resolve_frame`), so one corrupt frame fails alone.
pub fn frame_keys(
    snapshot: &Snapshot,
    frames: &[FrameKeyRequest],
    theme: &str,
) -> Result<Vec<FrameKey>> {
    let scoped = crate::engine::trusted(snapshot);
    // An unknown theme fails the whole request, as a full resolution pass did.
    scoped.check_theme(theme)?;
    frame_keys_with(snapshot, frames, theme, |frame_id| {
        scoped.resolve_frame(frame_id, theme)
    })
}

/// `frame_keys` with nodes already resolved for `theme`, every frame read from them.
pub fn frame_keys_resolved(
    snapshot: &Snapshot,
    resolved: &ResolvedNodes,
    frames: &[FrameKeyRequest],
    theme: &str,
) -> Result<Vec<FrameKey>> {
    frame_keys_with(snapshot, frames, theme, |_| Ok(resolved))
}

/// `frame_keys` resolving each frame through `resolve`, for callers that keep resolved
/// frames per revision. A frame whose resolution fails carries that error as its key.
pub fn frame_keys_with<R: Borrow<ResolvedNodes>>(
    snapshot: &Snapshot,
    frames: &[FrameKeyRequest],
    theme: &str,
    mut resolve: impl FnMut(&str) -> Result<R>,
) -> Result<Vec<FrameKey>> {
    frames
        .iter()
        .map(|frame| {
            let options = SceneOptions {
                frame_id: frame.frame_id.clone(),
                width: frame.width,
                height: frame.height,
                theme: theme.into(),
                state: "default".into(),
            };
            // The budget check precedes resolution, as in `frame_content_basis`.
            let basis = check_viewport(options.width, options.height, 1.0)
                .and_then(|()| resolve(&frame.frame_id))
                .and_then(|resolved| frame_content_basis(snapshot, resolved.borrow(), &options));
            let (digest, error) = match basis {
                Ok(basis) => (Some(digest(&serde_json::to_vec(&basis)?)), None),
                Err(error) => (None, Some(error)),
            };
            Ok(FrameKey {
                frame_id: frame.frame_id.clone(),
                digest,
                error,
            })
        })
        .collect()
}

pub fn frame_keys_json(snapshot_json: &str, frames_json: &str, theme: &str) -> Result<String> {
    let snapshot: Snapshot = serde_json::from_str(snapshot_json)?;
    let frames: Vec<FrameKeyRequest> = serde_json::from_str(frames_json)?;
    Ok(serde_json::to_string(&frame_keys(
        &snapshot, &frames, theme,
    )?)?)
}

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
