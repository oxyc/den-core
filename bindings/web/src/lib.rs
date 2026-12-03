//! Transport only. No sync policy is implemented in bindings.
use wasm_bindgen::prelude::*;

/// Every op but the assistant's, which `den-core-web-assistant` carries in a module of its own.
#[wasm_bindgen]
pub fn evaluate(request: &str) -> String {
    den_sync::evaluate_core(request)
}

#[cfg(test)]
mod tests {
    use super::evaluate;

    #[test]
    fn namespaced_identity_crosses_the_web_binding_unchanged() {
        let response = evaluate(
            r#"{"op":"identity_key_v1","kind":"content","identity":{"namespace":"addon:11111111111111111111111111111111","type":"movie","id":"local-7"}}"#,
        );
        assert_eq!(
            response,
            r#"{"ok":"c1:eyJpZCI6ImxvY2FsLTciLCJuYW1lc3BhY2UiOiJhZGRvbjoxMTExMTExMTExMTExMTExMTExMTExMTExMTExMTExMSIsInR5cGUiOiJtb3ZpZSJ9","version":1}"#
        );
    }
}
