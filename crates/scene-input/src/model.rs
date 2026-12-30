use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub const SCHEMA_VERSION: u32 = 4;
pub const MAX_BATCH_OPS: usize = 500;
pub const MAX_BATCH_BYTES: usize = 2 * 1024 * 1024;
/// Bytes of one asset or font (Task 56). Fixed, not configurable: it also bounds reads of stored
/// assets and bundle validation, so lowering it would make stored assets unreadable. Its base64
/// form (32 MiB) fits the export font CSS (40 MiB) and job (48 MiB) budgets.
pub const MAX_ASSET_BYTES: usize = 24 * 1024 * 1024;
/// `MAX_ASSET_BYTES` in MiB, for messages.
pub const MAX_ASSET_MIB: usize = MAX_ASSET_BYTES / (1024 * 1024);
/// Assets one `import_assets` call commits as a single revision, and their total bytes.
pub const MAX_IMPORT_ITEMS: usize = 50;
pub const MAX_IMPORT_BYTES: usize = 64 * 1024 * 1024;
/// Authored and expanded nodes per project. The Task24 benchmark feature raises it further.
#[cfg(not(feature = "large-project-bench"))]
pub const MAX_NODES: usize = 1_000_000;
#[cfg(feature = "large-project-bench")]
pub const MAX_NODES: usize = 2_000_000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Page,
    Frame,
    Group,
    Rectangle,
    Text,
    Image,
    Instance,
    /// Path data with a fill and a stroke: an icon or a shape (Task 61).
    Vector,
}
impl NodeKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Page => "page",
            Self::Frame => "frame",
            Self::Group => "group",
            Self::Rectangle => "rectangle",
            Self::Text => "text",
            Self::Image => "image",
            Self::Instance => "instance",
            Self::Vector => "vector",
        }
    }
    pub fn container(&self) -> bool {
        matches!(self, Self::Page | Self::Frame | Self::Group)
    }
    /// Whether nodes of this kind may be a parent: containers, and instances, whose
    /// authored children fill the slots of their master (`props.slotId`).
    pub fn accepts_children(&self) -> bool {
        self.container() || *self == Self::Instance
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Node {
    pub id: String,
    pub parent_id: Option<String>,
    pub sort_key: i64,
    pub kind: NodeKind,
    pub props: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Token {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub token_type: String,
    pub value: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Style {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub value: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    pub id: String,
    pub content_hash: String,
    pub media_type: String,
    pub byte_size: u64,
    /// Opaque, content addressed key relative to assets/. Never an absolute path.
    pub relative_key: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Font {
    pub id: String,
    pub family: String,
    pub weight: u16,
    pub style: String,
    pub asset_id: Option<String>,
    pub bundled_id: Option<String>,
    pub content_hash: Option<String>,
    pub license: Option<String>,
    pub status: String,
    /// Of a variable face; empty for a static one. Absent when not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axes: Option<Vec<FontAxis>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FontAxis {
    pub tag: String,
    pub min: f32,
    pub default: f32,
    pub max: f32,
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PrivacyStatus {
    #[default]
    Private,
    Public,
}

impl PrivacyStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Public => "public",
        }
    }

    pub fn from_storage(value: &str) -> crate::Result<Self> {
        match value {
            "private" => Ok(Self::Private),
            "public" => Ok(Self::Public),
            _ => Err(crate::StorageError::new(
                "PROJECT_INVALID",
                "Project privacy status is invalid",
            )),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMeta {
    pub project_id: String,
    pub slug: String,
    pub name: String,
    pub schema_version: u32,
    pub revision: u64,
    #[serde(default, rename = "privacy_status")]
    pub privacy_status: PrivacyStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Retention {
    pub oldest_commit_revision: u64,
    pub idempotency_policy: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub schema_version: u32,
    pub project_id: String,
    pub slug: String,
    pub name: String,
    pub revision: u64,
    pub nodes: Vec<Node>,
    pub tokens: Vec<Token>,
    pub styles: Vec<Style>,
    pub assets: Vec<Asset>,
    pub fonts: Vec<Font>,
    #[serde(default)]
    pub notes: Vec<Note>,
    pub retention: Retention,
}

mod note_limits;
mod notes;
mod requests;
pub use note_limits::*;
pub use notes::*;
pub use requests::*;
