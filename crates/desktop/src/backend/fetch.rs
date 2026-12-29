//! Fonts and images for the open tabs.
use super::{Message, Worker};
use crate::{
    board::{Resource, ResourceKind},
    source::SourceError,
};
use fagent_paint_core::{decode_image, DecodedImage, RenderOptions};
use sha2::{Digest, Sha256};
use std::time::Duration;

/// Fonts and images fetched at once.
pub(super) const FETCHES: usize = 6;
/// Pauses before one is asked for again that the server could not send at that moment. Its frame
/// waits meanwhile; what fails after that is asked for again by a reload or a new connection.
pub(super) const REFETCH: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(3)];

impl Worker {
    pub(super) fn fetch(&mut self, project: String, resource: Resource, media: Option<String>) {
        let Some(source) = self.source.clone() else {
            return;
        };
        let (notify, slots) = (self.notify.clone(), self.slots.clone());
        let fetches = self.fetches.entry(project.clone()).or_default();
        fetches.spawn(async move {
            let mut pauses = REFETCH.into_iter();
            let (_slot, bytes) = loop {
                let slot = slots.clone().acquire_owned().await;
                let bytes = match resource.kind {
                    ResourceKind::Font => source.font(&project, &resource.id).await,
                    ResourceKind::Image => source.asset(&project, resource.source()).await,
                };
                let bytes = bytes
                    .inspect_err(|error| eprintln!("{:?} {}: {error}", resource.kind, resource.id));
                let again = bytes.as_ref().is_err_and(SourceError::is_temporary);
                let Some(pause) = pauses.next().filter(|_| again) else {
                    break (slot, bytes.ok());
                };
                drop(slot);
                tokio::time::sleep(pause).await;
            };
            notify(match resource.kind {
                // The engine checks the hash when it loads the font.
                ResourceKind::Font => Message::Font {
                    project,
                    resource,
                    bytes,
                },
                ResourceKind::Image => {
                    let wanted = resource.clone();
                    let image = tokio::task::spawn_blocking(move || {
                        decode(&bytes?, &wanted, media.as_deref()?)
                    })
                    .await
                    .unwrap_or_default();
                    Message::Image {
                        project,
                        resource,
                        image,
                    }
                }
            });
        });
    }
}

/// The pixels of `image`, adjusted where it says so. `None` when the bytes are not those of the manifest,
/// or no image.
pub(super) fn decode(bytes: &[u8], image: &Resource, media: &str) -> Option<DecodedImage> {
    let digest: String = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if !digest.eq_ignore_ascii_case(&image.hash) {
        eprintln!("image: the bytes do not match their manifest");
        return None;
    }
    let mut decoded = decode_image(bytes, media, &RenderOptions::default())
        .inspect_err(|error| eprintln!("image: {error:?}"))
        .ok()?;
    fagent_paint_vello::adjust(&image.id, &mut decoded.rgba);
    Some(decoded)
}
