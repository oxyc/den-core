//! Hearth jobs v1's provider-neutral client records.

use serde_json::{Map, Value};
use std::collections::HashSet;

const INVALID: &str = "invalid_hearth_jobs";
const SAFE: u64 = 9_007_199_254_740_991;

pub(crate) fn is_legacy_download(name: &str) -> bool {
    name.starts_with("download:")
}

/// Preserve the library-v4 tombstone join while frozen rows await Hearth's one-time conversion.
pub(crate) fn clean_legacy_download(values: &mut Map<String, Value>) -> Result<(), String> {
    let Some(removed) = values.get("removed") else {
        return Ok(());
    };
    let at = crate::wire::stamp(&removed["at"])?;
    let mut dropped = Vec::new();
    for (key, value) in values.iter() {
        if key != "removed" && crate::wire::stamp(&value["at"])? < at {
            dropped.push(key.clone());
        }
    }
    for key in dropped {
        values.remove(&key);
    }
    Ok(())
}

fn object<'a>(value: &'a Value, keys: &[&str]) -> Result<&'a Map<String, Value>, String> {
    let object = value.as_object().ok_or(INVALID)?;
    if object.len() != keys.len() || !keys.iter().all(|key| object.contains_key(*key)) {
        return Err(INVALID.into());
    }
    Ok(object)
}

fn object_with_optional<'a>(
    value: &'a Value,
    required: &[&str],
    optional: &[&str],
) -> Result<&'a Map<String, Value>, String> {
    let object = value.as_object().ok_or(INVALID)?;
    if !required.iter().all(|key| object.contains_key(*key))
        || object
            .keys()
            .any(|key| !required.contains(&key.as_str()) && !optional.contains(&key.as_str()))
    {
        return Err(INVALID.into());
    }
    Ok(object)
}

fn opaque(value: Option<&Value>) -> bool {
    value
        .and_then(Value::as_str)
        .is_some_and(|text| !text.is_empty())
}

fn time(value: Option<&Value>) -> Option<u64> {
    value.and_then(Value::as_u64).filter(|value| *value <= SAFE)
}

fn target(value: &Value, expected: Option<&str>) -> Result<(), String> {
    let target = object(value, &["kind", "ref"])?;
    let kind = target["kind"].as_str().ok_or(INVALID)?;
    if !matches!(kind, "film" | "episode" | "season")
        || expected.is_some_and(|expected| kind != expected)
        || !opaque(target.get("ref"))
    {
        return Err(INVALID.into());
    }
    Ok(())
}

fn request(value: &Value) -> Result<(), String> {
    let record = object(
        value,
        &["requestId", "kind", "target", "status", "requestedAt"],
    )?;
    let kind = record["kind"].as_str().ok_or(INVALID)?;
    if !opaque(record.get("requestId"))
        || !matches!(
            record["status"].as_str(),
            Some("active" | "completed" | "cancelled")
        )
        || time(record.get("requestedAt")).is_none()
    {
        return Err(INVALID.into());
    }
    target(&record["target"], Some(kind))
}

fn reference(value: &Value) -> Result<(), String> {
    let record = object(value, &["referenceId", "requestId", "jobId", "status"])?;
    if !["referenceId", "requestId", "jobId"]
        .iter()
        .all(|key| opaque(record.get(*key)))
        || !matches!(
            record["status"].as_str(),
            Some("active" | "completed" | "cancelled")
        )
    {
        return Err(INVALID.into());
    }
    Ok(())
}

fn actions(state: &str) -> Option<&'static [&'static str]> {
    match state {
        "queued" | "wanted" | "active" => Some(&["cancel"]),
        "failed" => Some(&["retry", "cancel"]),
        "completed" | "cancelled" => Some(&[]),
        _ => None,
    }
}

pub(crate) fn validate_job(value: &Value) -> Result<(), String> {
    let record = object_with_optional(
        value,
        &[
            "jobId",
            "target",
            "state",
            "attempt",
            "actions",
            "createdAt",
            "updatedAt",
        ],
        &["progress"],
    )?;
    let state = record["state"].as_str().ok_or(INVALID)?;
    let expected_actions = actions(state).ok_or(INVALID)?;
    let actual = record["actions"].as_array().ok_or(INVALID)?;
    if !opaque(record.get("jobId"))
        || actual.len() != expected_actions.len()
        || !actual
            .iter()
            .zip(expected_actions)
            .all(|(actual, expected)| actual.as_str() == Some(expected))
        || record["attempt"]
            .as_u64()
            .is_none_or(|attempt| attempt == 0)
    {
        return Err(INVALID.into());
    }
    target(&record["target"], None)?;
    let created = time(record.get("createdAt")).ok_or(INVALID)?;
    let updated = time(record.get("updatedAt")).ok_or(INVALID)?;
    if updated < created {
        return Err(INVALID.into());
    }
    if let Some(progress) = record.get("progress") {
        if !matches!(state, "active" | "failed" | "completed") {
            return Err(INVALID.into());
        }
        let progress = object_with_optional(progress, &["completedBytes"], &["totalBytes"])?;
        let completed = time(progress.get("completedBytes")).ok_or(INVALID)?;
        if let Some(total) = progress.get("totalBytes") {
            let total = time(Some(total))
                .filter(|total| *total > 0)
                .ok_or(INVALID)?;
            if completed > total {
                return Err(INVALID.into());
            }
        }
    }
    Ok(())
}

/// Validate and return the neutral request/reference/job graph exactly as Hearth supplied it.
/// Exact record fields make provider identity, tickets and scheduler state impossible to smuggle into a client read.
pub fn project(value: &Value) -> Result<Value, String> {
    let store = object(value, &["requests", "references", "jobs"])?;
    let requests = store["requests"].as_array().ok_or(INVALID)?;
    let references = store["references"].as_array().ok_or(INVALID)?;
    let jobs = store["jobs"].as_array().ok_or(INVALID)?;
    for value in requests {
        request(value)?;
    }
    for value in references {
        reference(value)?;
    }
    for value in jobs {
        validate_job(value)?;
    }
    let request_ids: HashSet<&str> = requests
        .iter()
        .filter_map(|value| value["requestId"].as_str())
        .collect();
    let reference_ids: HashSet<&str> = references
        .iter()
        .filter_map(|value| value["referenceId"].as_str())
        .collect();
    let job_ids: HashSet<&str> = jobs
        .iter()
        .filter_map(|value| value["jobId"].as_str())
        .collect();
    if request_ids.len() != requests.len()
        || reference_ids.len() != references.len()
        || job_ids.len() != jobs.len()
        || references.iter().any(|reference| {
            !request_ids.contains(reference["requestId"].as_str().unwrap_or_default())
                || !job_ids.contains(reference["jobId"].as_str().unwrap_or_default())
        })
    {
        return Err(INVALID.into());
    }
    Ok(value.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn actions_are_grants_not_inferred_from_progress() {
        let job = json!({"jobId":"job-a","target":{"kind":"film","ref":"content-a"},
            "state":"active","attempt":1,"progress":{"completedBytes":10,"totalBytes":100},
            "actions":["retry","cancel"],"createdAt":1,"updatedAt":2});
        assert_eq!(validate_job(&job), Err(INVALID.into()));
    }

    #[test]
    fn provider_execution_fields_are_not_client_records() {
        let graph = json!({"requests":[],"references":[],"jobs":[{
            "jobId":"job-a","target":{"kind":"episode","ref":"content-a"},"state":"active",
            "attempt":1,"actions":["cancel"],"createdAt":1,"updatedAt":2,"infoHash":"secret"}]});
        assert_eq!(project(&graph), Err(INVALID.into()));
    }
}
