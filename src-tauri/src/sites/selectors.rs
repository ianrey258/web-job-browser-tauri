//! Selectors that can be repaired without rebuilding the app.
//!
//! Each adapter ships a `*.selectors.json` compiled in. A site changing its
//! markup must not mean waiting for a new binary, so a repair is stored in
//! the database and layered over the bundled defaults at parse time.

use crate::error::{AppError, Result};
use std::collections::BTreeMap;

/// Selector key -> CSS selector, for the keys a site has had repaired.
/// Empty for a site running entirely on its bundled defaults.
pub type Overrides = BTreeMap<String, String>;

/// Bundled defaults with any repairs applied on top.
///
/// An override for a key the bundle does not define is ignored rather than
/// added: a repair is a correction to a known field, and an unknown key
/// means the repair was written against a different version of the adapter.
pub fn resolve<T: serde::de::DeserializeOwned>(bundled: &str, overrides: &Overrides) -> Result<T> {
    let mut value: serde_json::Value = serde_json::from_str(bundled)
        .map_err(|e| AppError::Other(format!("bad selector file: {e}")))?;

    if let Some(map) = value.as_object_mut() {
        for (key, selector) in overrides {
            if map.contains_key(key) {
                map.insert(key.clone(), serde_json::Value::String(selector.clone()));
            } else {
                tracing::warn!(
                    key,
                    "ignoring a repair for a selector this adapter has no field for"
                );
            }
        }
    }

    serde_json::from_value(value)
        .map_err(|e| AppError::Other(format!("selectors did not fit the adapter: {e}")))
}

/// The bundled selectors as a flat map, for showing what a repair changed.
pub fn defaults(bundled: &str) -> Overrides {
    serde_json::from_str::<serde_json::Value>(bundled)
        .ok()
        .and_then(|v| v.as_object().cloned())
        .map(|m| {
            m.into_iter().filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_string()))).collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Debug, Deserialize, PartialEq)]
    struct Two {
        card: String,
        title: String,
    }

    const BUNDLED: &str = r#"{"card": "div.old", "title": "h4"}"#;

    #[test]
    fn with_no_repairs_the_bundled_values_are_used() {
        let got: Two = resolve(BUNDLED, &Overrides::new()).unwrap();
        assert_eq!(got, Two { card: "div.old".into(), title: "h4".into() });
    }

    #[test]
    fn a_repair_replaces_only_its_own_key() {
        let mut o = Overrides::new();
        o.insert("card".into(), "article.new".into());
        let got: Two = resolve(BUNDLED, &o).unwrap();
        assert_eq!(got, Two { card: "article.new".into(), title: "h4".into() });
    }

    #[test]
    fn a_repair_for_an_unknown_key_is_ignored_not_added() {
        // A repair written against a different adapter version would
        // otherwise fail deserialization and break every search.
        let mut o = Overrides::new();
        o.insert("nonexistent".into(), "div.x".into());
        let got: Two = resolve(BUNDLED, &o).unwrap();
        assert_eq!(got, Two { card: "div.old".into(), title: "h4".into() });
    }

    #[test]
    fn defaults_lists_what_a_repair_would_replace() {
        let d = defaults(BUNDLED);
        assert_eq!(d.get("card").map(String::as_str), Some("div.old"));
        assert_eq!(d.len(), 2);
    }

    #[test]
    fn a_broken_bundle_is_an_error_not_a_panic() {
        assert!(resolve::<Two>("{not json", &Overrides::new()).is_err());
    }
}
