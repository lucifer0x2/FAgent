//! What the references in a node's properties name: the project's tokens, styles and fonts.
use fagent_storage::{Font, Snapshot, Style, Token};
use serde_json::Value;
use std::{collections::HashMap, sync::Arc};

/// The longest alias chain storage accepts.
const MAX_ALIASES: usize = 32;

pub struct Registry {
    /// The project's resources, without its nodes.
    header: Arc<Snapshot>,
    /// Places in the lists of `header`, by ID.
    tokens: HashMap<String, usize>,
    styles: HashMap<String, usize>,
    fonts: HashMap<String, usize>,
}

impl Registry {
    pub fn new(header: Arc<Snapshot>) -> Self {
        Self {
            tokens: places(&header.tokens, |token| &token.id),
            styles: places(&header.styles, |style| &style.id),
            fonts: places(&header.fonts, |font| &font.id),
            header,
        }
    }

    pub fn token(&self, id: &str) -> Option<&Token> {
        Some(&self.header.tokens[*self.tokens.get(id)?])
    }

    pub fn style(&self, id: &str) -> Option<&Style> {
        Some(&self.header.styles[*self.styles.get(id)?])
    }

    pub fn font(&self, id: &str) -> Option<&Font> {
        Some(&self.header.fonts[*self.fonts.get(id)?])
    }

    /// The literal a token has under `theme`, through its aliases (`docs/RESOLUTION.md`).
    pub fn literal(&self, token: &str, theme: &str) -> Option<&Value> {
        let mut id = token;
        for _ in 0..=MAX_ALIASES {
            let value = &self.token(id)?.value;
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

fn places<T>(list: &[T], id: impl Fn(&T) -> &String) -> HashMap<String, usize> {
    let places = list.iter().enumerate();
    places.map(|(at, item)| (id(item).clone(), at)).collect()
}

#[cfg(test)]
mod tests {
    use crate::tab::fixture;
    use serde_json::{json, Value};

    #[test]
    fn a_token_resolves_through_aliases_under_its_theme() {
        let token = |id: &str, value: Value| json!({"id":id,"name":id,"value":value});
        let document = fixture::document(json!({"tokens":[
            token("ink", json!("#111111")),
            token("paper", json!("#ffffff")),
            token(
                "text",
                json!({"default":{"aliasId":"ink"},"themes":{"dark":{"aliasId":"paper"}}}),
            ),
            token("title", json!({"aliasId":"text"})),
            token("loop", json!({"aliasId":"loop"})),
        ]}));
        let registry = document.registry();
        assert_eq!(registry.literal("title", "default").unwrap(), "#111111");
        assert_eq!(registry.literal("title", "dark").unwrap(), "#ffffff");
        assert_eq!(registry.literal("title", "unknown").unwrap(), "#111111");
        assert!(registry.literal("loop", "default").is_none());
        assert!(registry.literal("gone", "default").is_none());
    }
}
