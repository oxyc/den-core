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
    use serde_json::{json, Value};

    #[test]
    fn web_exposes_the_same_neutral_jobs_boundary() {
        let call = |request: Value| -> Value {
            serde_json::from_str(&evaluate(&request.to_string())).unwrap()
        };
        let records = json!({"requests":[], "references":[], "jobs":[]});
        assert_eq!(
            call(json!({"op":"jobs_project", "records":records}))["ok"],
            records
        );
        let extra_field = json!({"requests":[], "references":[], "jobs":[{
            "jobId":"job-a","target":{"kind":"film","ref":"content-a"},"state":"queued",
            "attempt":1,"actions":["cancel"],"createdAt":1,"updatedAt":1,"scheduler":"state"}]});
        assert_eq!(
            call(json!({"op":"jobs_project", "records":extra_field}))["error"],
            "invalid_hearth_jobs"
        );
        // Hearth's execution policy lives in den-provider-policy, which no binding links.
        assert_eq!(
            call(json!({"op":"rank_releases", "releases":[]}))["error"],
            "invalid_request"
        );
        assert_eq!(
            call(json!({"op":"download_status", "row":{}, "now":0}))["error"],
            "invalid_request"
        );
    }
}
