//! What of a computed scene the HTML preview cannot make itself, as data URIs: the tiles of noise and
//! patterns, meshes, and nodes with effects on whole pixels. Drawn when it is asked for, from the
//! scene of a job and the resources that scene names; designs without any never ask.
use super::{export_resources::AssetSource, native, resource_bytes::ResourceBytes};
use crate::{
    error::{ApiError, Result},
    state::AppState,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use fagent_paint_core::{PaintScene, RenderOptions};
use fagent_paint_vello::export::{pictures, Embedded};
use serde_json::{json, Value};
use std::time::Instant;

/// `{paints:[{paint, uri, area}], nodes:[{nodeId, uri, area}], outlines:[{nodeId, parts:[d]}]}` of render
/// job `id`; `area` is x, y, width and height in px, as [`Embedded::area`], and `d` the outline of a
/// stroke that tapers, by the parts of its vector.
pub(crate) async fn of_job(state: &AppState, id: &str) -> Result<Value> {
    let job = state.jobs.get(id).await?;
    let scene = job.get("scene").filter(|scene| scene.is_object());
    let scene = scene.cloned().ok_or_else(|| {
        ApiError::new(
            "IMAGE_NOT_READY",
            "The scene is pending or failed; inspect job error",
        )
    })?;
    let deadline = Instant::now() + state.config.job_timeout;
    let source = AssetSource {
        store: state.store.clone(),
        project_id: job["projectId"].as_str().unwrap_or_default().to_owned(),
        cached: None,
        deadline: None,
    };
    native::blocking(deadline, move |control| {
        let scene: PaintScene = serde_json::from_value(scene)?;
        let mut bytes = ResourceBytes::default();
        for font in &scene.fonts {
            bytes
                .fonts
                .insert(font.id.clone(), source.read_font(&font.id)?);
            control.check()?;
        }
        for asset in &scene.assets {
            // One that is gone is a placeholder, as in the preview around it.
            if let Ok(found) = source.read_asset(&asset.id) {
                bytes.assets.insert(asset.id.clone(), found);
            }
            control.check()?;
        }
        let cancelled = || control.check().is_err();
        let options = RenderOptions {
            strict: false,
            // Nothing as large as the frame is drawn.
            max_pixels: u64::MAX,
            cancelled: Some(&cancelled),
            ..RenderOptions::default()
        };
        let made = pictures(&scene, &bytes.paint(), &options);
        control.check()?;
        let made = made.map_err(|error| ApiError::new(&error.code, &error.message))?;
        let with = |key: &str, value: Value, picture: &Embedded| {
            let uri = format!("data:image/png;base64,{}", STANDARD.encode(&picture.png));
            json!({key:value,"uri":uri,"area":picture.area})
        };
        let paints = made.paints.iter();
        let nodes = made.nodes.iter();
        let mut budget = fagent_vector::Budget::default();
        let outlines = scene.nodes.iter().filter_map(|n| {
            let parts = crate::svg::tapers(n.vector.as_deref()?, &mut budget)?;
            Some(json!({"nodeId":n.id,"parts":parts}))
        });
        let outlines: Vec<_> = outlines.collect();
        Ok(json!({
            "paints":paints.map(|(paint, p)| with("paint", json!(paint), p)).collect::<Vec<_>>(),
            "nodes":nodes.map(|(id, p)| with("nodeId", json!(id), p)).collect::<Vec<_>>(),
            "outlines":outlines,
        }))
    })
    .await
}
