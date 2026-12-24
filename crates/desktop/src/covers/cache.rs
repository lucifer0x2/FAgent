//! Covers on disk: one PNG per project in `covers/` of the config dir. The revision, the page
//! count and whether the project was skipped are text chunks of the same file, so a cover and
//! what is said about it are always replaced together.
use super::{Cover, Picture};
use crate::files;
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

pub const DIR: &str = "covers";
/// Grows when a cover is drawn differently, so no old picture is used again.
const FORMAT: &str = "1";
const LIMITS: Limits = Limits {
    files: 500,
    bytes: 64 * 1024 * 1024,
};
/// No cover is larger; another file with a cover's name is not read.
const MAX_SIDE: u32 = 4096;

const REVISION: &str = "fagent-revision";
const PAGES: &str = "fagent-pages";
const SKIPPED: &str = "fagent-skipped";

#[derive(Clone, Copy)]
struct Limits {
    files: usize,
    bytes: u64,
}

/// The file name of a project's cover on one connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key(String);

impl Key {
    pub fn new(connection: &str, project: &str) -> Self {
        let mut hash = Sha256::new();
        for part in [FORMAT, connection, project] {
            // The length keeps ("ab", "c") and ("a", "bc") apart.
            hash.update((part.len() as u64).to_le_bytes());
            hash.update(part);
        }
        let digest = hash.finalize();
        let name: String = digest[..16].iter().map(|b| format!("{b:02x}")).collect();
        Self(format!("{name}.png"))
    }
}

#[derive(Debug, Clone)]
pub struct Cache {
    dir: PathBuf,
}

impl Cache {
    pub fn new(config_dir: &Path) -> Self {
        Self {
            dir: config_dir.join(DIR),
        }
    }

    /// The last cover of the project, whatever its revision. An unreadable file is none.
    pub fn read(&self, key: &Key) -> Option<Cover> {
        let bytes = fs::read(self.dir.join(&key.0)).ok()?;
        decode(&bytes)
    }

    /// Replaces the project's cover and drops the oldest files over the limits.
    pub fn write(&self, key: &Key, cover: &Cover) -> io::Result<()> {
        let bytes = encode(cover).map_err(io::Error::other)?;
        files::write_bytes(&self.dir.join(&key.0), &bytes)?;
        self.trim(LIMITS)
    }

    fn trim(&self, limits: Limits) -> io::Result<()> {
        let mut covers: Vec<(SystemTime, u64, PathBuf)> = fs::read_dir(&self.dir)?
            .filter_map(|entry| {
                let entry = entry.ok()?;
                let data = entry.metadata().ok().filter(fs::Metadata::is_file)?;
                Some((data.modified().ok()?, data.len(), entry.path()))
            })
            .collect();
        covers.sort_unstable_by(|a, b| b.cmp(a));
        let mut bytes = 0;
        for (index, (_, size, path)) in covers.iter().enumerate() {
            bytes += size;
            if index >= limits.files || bytes > limits.bytes {
                fs::remove_file(path)?;
            }
        }
        Ok(())
    }
}

fn encode(cover: &Cover) -> Result<Vec<u8>, png::EncodingError> {
    // A PNG has at least one pixel; a cover without a picture gets a transparent one.
    let (width, height, rgba) = match &cover.picture {
        Some(picture) => (picture.width, picture.height, picture.rgba.as_slice()),
        None => (1, 1, &[0; 4][..]),
    };
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    for (keyword, value) in [
        (REVISION, cover.revision.to_string()),
        (PAGES, cover.pages.to_string()),
        (SKIPPED, cover.skipped.to_string()),
    ] {
        encoder.add_text_chunk(keyword.into(), value)?;
    }
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgba)?;
    writer.finish()?;
    Ok(bytes)
}

fn decode(bytes: &[u8]) -> Option<Cover> {
    let mut reader = png::Decoder::new(io::Cursor::new(bytes)).read_info().ok()?;
    let info = reader.info();
    let (width, height) = (info.width, info.height);
    let text = |keyword: &str| {
        let chunks = &info.uncompressed_latin1_text;
        let chunk = chunks.iter().find(|chunk| chunk.keyword == keyword)?;
        Some(chunk.text.clone())
    };
    let revision = text(REVISION)?.parse().ok()?;
    let pages = text(PAGES)?.parse().ok()?;
    let skipped = text(SKIPPED)?.parse().ok()?;
    let is_rgba = info.color_type == png::ColorType::Rgba && info.bit_depth == png::BitDepth::Eight;
    if !is_rgba || width > MAX_SIDE || height > MAX_SIDE {
        return None;
    }
    let picture = if (width, height) == (1, 1) {
        None
    } else {
        let mut rgba = vec![0; reader.output_buffer_size()?];
        reader.next_frame(&mut rgba).ok()?;
        Some(Picture {
            width,
            height,
            rgba,
        })
    };
    Some(Cover {
        revision,
        pages,
        picture,
        skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cover(revision: u64, picture: bool) -> Cover {
        Cover {
            revision,
            pages: 3,
            picture: picture.then(|| Picture {
                width: 2,
                height: 1,
                rgba: vec![1, 2, 3, 255, 200, 100, 50, 128],
            }),
            skipped: !picture,
        }
    }

    #[test]
    fn a_key_names_one_project_of_one_connection() {
        let key = Key::new("sqlite /data", "project");
        assert_eq!(key, Key::new("sqlite /data", "project"));
        assert_ne!(key, Key::new("sqlite /other", "project"));
        assert_ne!(Key::new("ab", "c"), Key::new("a", "bc"));
        let (name, extension) = key.0.split_once('.').unwrap();
        assert!(name.len() == 32 && name.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(extension, "png", "nothing of the connection is in the name");
    }

    #[test]
    fn a_new_revision_replaces_the_cover_and_what_is_known_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::new(dir.path());
        let key = Key::new("sqlite", "p");
        assert_eq!(cache.read(&key), None);
        for cover in [cover(7, true), cover(8, false)] {
            cache.write(&key, &cover).unwrap();
            assert_eq!(cache.read(&key), Some(cover));
        }
        assert_eq!(fs::read_dir(dir.path().join(DIR)).unwrap().count(), 1);
        fs::write(dir.path().join(DIR).join(&key.0), "no picture").unwrap();
        assert_eq!(cache.read(&key), None);
    }

    #[test]
    fn the_folder_is_bounded_by_files_and_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::new(dir.path());
        let keys: Vec<Key> = (0..4).map(|i| Key::new("c", &i.to_string())).collect();
        for (age, key) in keys.iter().enumerate() {
            cache.write(key, &cover(1, true)).unwrap();
            let at = SystemTime::now() - std::time::Duration::from_secs(60 * (age as u64 + 1));
            let file = fs::File::options()
                .write(true)
                .open(cache.dir.join(&key.0))
                .unwrap();
            file.set_modified(at).unwrap();
        }
        let size = fs::metadata(cache.dir.join(&keys[0].0)).unwrap().len();
        let left = |limits| {
            cache.trim(limits).unwrap();
            let read = |key: &&Key| cache.read(key).is_some();
            keys.iter().filter(read).cloned().collect::<Vec<_>>()
        };
        let (files, bytes) = (3, u64::MAX);
        assert_eq!(left(Limits { files, bytes }), keys[..3], "the oldest goes");
        let bytes = 2 * size;
        assert_eq!(left(Limits { files, bytes }), keys[..2]);
    }
}
