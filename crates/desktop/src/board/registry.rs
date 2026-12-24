//! What the references in a node's properties name: the project's tokens, styles and fonts.
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;

/// The longest alias chain storage accepts.
const MAX_ALIASES: usize = 32;

#[derive(Debug, Default)]
pub struct Registry {
    tokens: HashMap<String, Token>,
    styles: HashMap<String, Style>,
    fonts: HashMap<String, Font>,
}

#[derive(Debug, Deserialize)]
pub struct Token {
    id: String,
    pub name: String,
    value: Value,
}

#[derive(Debug, Deserialize)]
pub struct Style {
    id: String,
    pub name: String,
    /// `fill` (a color or gradient) or `text` (an object of text properties).
    pub kind: String,
    pub value: Value,
}

#[derive(Debug, Deserialize)]
pub struct Font {
    id: String,
    pub family: String,
    pub weight: u16,
    /// `normal` or `italic`.
    pub style: String,
}

impl Registry {
    pub fn new(tokens: Vec<Token>, styles: Vec<Style>, fonts: Vec<Font>) -> Self {
        Self {
            tokens: tokens.into_iter().map(|t| (t.id.clone(), t)).collect(),
            styles: styles.into_iter().map(|s| (s.id.clone(), s)).collect(),
            fonts: fonts.into_iter().map(|f| (f.id.clone(), f)).collect(),
        }
    }

    pub fn token(&self, id: &str) -> Option<&Token> {
        self.tokens.get(id)
    }

    pub fn style(&self, id: &str) -> Option<&Style> {
        self.styles.get(id)
    }

    pub fn font(&self, id: &str) -> Option<&Font> {
        self.fonts.get(id)
    }

    /// The literal a token has under `theme`, through its aliases (`docs/RESOLUTION.md`).
    pub fn literal(&self, token: &str, theme: &str) -> Option<&Value> {
        let mut id = token;
        for _ in 0..=MAX_ALIASES {
            let value = &self.tokens.get(id)?.value;
            let themed = value.get("themes").and_then(|themes| themes.get(theme));
            let value = themed.or_else(|| value.get("default")).unwrap_or(value);
            match value.get("aliasId").and_then(Value::as_str) {
                Some(next) => id = next,
                None => return Some(value),
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_token_resolves_through_aliases_under_its_theme() {
        let token = |id: &str, value: Value| Token {
            id: id.into(),
            name: id.into(),
            value,
        };
        let registry = Registry::new(
            vec![
                token("ink", json!("#111111")),
                token("paper", json!("#ffffff")),
                token(
                    "text",
                    json!({"default":{"aliasId":"ink"},"themes":{"dark":{"aliasId":"paper"}}}),
                ),
                token("title", json!({"aliasId":"text"})),
                token("loop", json!({"aliasId":"loop"})),
            ],
            Vec::new(),
            Vec::new(),
        );
        assert_eq!(registry.literal("title", "default").unwrap(), "#111111");
        assert_eq!(registry.literal("title", "dark").unwrap(), "#ffffff");
        assert_eq!(registry.literal("title", "unknown").unwrap(), "#111111");
        assert!(registry.literal("loop", "default").is_none());
        assert!(registry.literal("gone", "default").is_none());
    }
}
