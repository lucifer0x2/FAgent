//! Where a source failed to parse: 1-based line and character column, a message and, for an
//! unknown key, the key the author most likely meant.
use crate::error::ApiError;
use fagent_storage::StorageError;
use serde_json::json;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OcdError {
    pub line: usize,
    pub column: usize,
    pub message: String,
    pub suggestion: Option<String>,
    pub class: Class,
}

/// What an error rests on, so that one an earlier error may have caused is left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// On the token it points at.
    Plain,
    /// On something its line lacks: it may be what an earlier error dropped.
    Lacking,
    /// On the line's place in the tree: unknown once any nesting is wrong.
    Placed,
    /// The nesting itself. Wrong indentation has one cause, however many lines show it.
    Nesting,
}

pub type Result<T> = std::result::Result<T, OcdError>;

impl OcdError {
    pub fn new(line: usize, column: usize, message: impl Into<String>) -> Self {
        Self {
            line,
            column,
            message: message.into(),
            suggestion: None,
            class: Class::Plain,
        }
    }
    pub fn class(mut self, class: Class) -> Self {
        self.class = class;
        self
    }
    pub fn suggest(mut self, suggestion: Option<&str>) -> Self {
        self.suggestion = suggestion.map(Into::into);
        self
    }
}

impl From<OcdError> for ApiError {
    fn from(e: OcdError) -> Self {
        ApiError::from(&e)
    }
}

/// `SOURCE_PARSE_FAILED` with `field:"source"`, `line`, `column` and, when known, the same
/// top-level `suggestion` field that property validation errors carry.
impl From<&OcdError> for ApiError {
    fn from(e: &OcdError) -> Self {
        let mut error = StorageError::new("SOURCE_PARSE_FAILED", &e.message);
        error.field = Some("source".into());
        if e.suggestion.is_some() {
            error.node_context().suggestion = e.suggestion.clone();
        }
        ApiError::from(error)
            .with_detail("line", json!(e.line))
            .with_detail("column", json!(e.column))
    }
}
