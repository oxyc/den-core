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
        let provider_job = json!({"requests":[], "references":[], "jobs":[{
            "jobId":"job-a","target":{"kind":"film","ref":"content-a"},"state":"queued",
            "attempt":1,"actions":["cancel"],"createdAt":1,"updatedAt":1,"infoHash":"provider-state"}]});
        assert_eq!(
            call(json!({"op":"jobs_project", "records":provider_job}))["error"],
            "invalid_hearth_jobs"
        );
        let rank = call(json!({"op":"rank_releases", "releases":[]}));
        // A package-only Web build omits Hearth. Workspace-wide tests also build den-sync as a member, so Cargo's
        // additive feature unification enables Hearth in that test graph.
        if den_sync::HEARTH_POLICY_ENABLED {
            assert!(rank.get("ok").is_some());
        } else {
            assert_eq!(rank["error"], "invalid_request");
            assert_eq!(
                call(json!({"op":"download_status", "row":{}, "now":0}))["error"],
                "invalid_request"
            );
        }
    }
}
