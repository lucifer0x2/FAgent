//! Shared text-style and node checks; metrics enums deliberately have no token type.
use super::values::number;
use crate::error::*;
use serde_json::Value;

pub(super) fn text_property(key: &str, value: &Value) -> Result<()> {
    if super::text_look::KEYS.contains(&key) {
        return super::text_look::check(key, value);
    }
    let allowed: &[&str] = match key {
        "letterSpacing" => return number(value, -1000., 1000., key),
        "maxLines" => {
            return match value.as_u64() {
                Some(1..=10_000) => Ok(()),
                _ => Err(StorageError::validation(
                    key,
                    "maxLines must be an integer from 1 to 10000",
                )),
            }
        }
        "textOverflow" => &["clip", "ellipsis"],
        "textWrap" => &["wrap", "nowrap"],
        "textAlign" => &["left", "center", "right"],
        "textTransform" => &["none", "uppercase", "lowercase", "capitalize"],
        _ => unreachable!("text property dispatch"),
    };
    if value.as_str().is_some_and(|s| allowed.contains(&s)) {
        Ok(())
    } else {
        Err(StorageError::validation(
            key,
            &format!("{key} must be {}", allowed.join(" or ")),
        ))
    }
}
