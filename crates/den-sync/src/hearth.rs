//! Server-only Hearth policy: legacy queue execution and its one-time neutral job conversion.

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

const INVALID: &str = "invalid_hearth_jobs";

#[derive(Clone)]
struct Meaning {
    source_name: String,
    request_key: String,
    target: Value,
    state: &'static str,
    requested_at: u64,
    release_identity: Option<String>,
    work_key: Option<String>,
}

fn exact(object: &Map<String, Value>, keys: &[&str]) -> bool {
    object.len() == keys.len() && keys.iter().all(|key| object.contains_key(*key))
}

fn opaque(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

fn timestamp(value: Option<&Value>) -> Option<u64> {
    value
        .and_then(Value::as_u64)
        .filter(|value| *value <= crate::wire::MAX_SAFE_INTEGER)
}

fn deterministic_id(prefix: &str, cutover: &str, source: &str) -> String {
    let digest = Sha256::digest(crate::library_v4::jcs::jcs(&json!([
        prefix, cutover, source
    ])));
    format!("{prefix}_{}", hex(&digest[..8]))
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(DIGITS[(byte >> 4) as usize] as char);
        text.push(DIGITS[(byte & 15) as usize] as char);
    }
    text
}

fn stamped<'a>(values: &'a Map<String, Value>, name: &str) -> Result<Option<&'a Value>, String> {
    let Some(entry) = values.get(name) else {
        return Ok(None);
    };
    let entry = entry.as_object().ok_or("invalid_legacy_row")?;
    if !exact(entry, &["value", "at"]) {
        return Err("invalid_legacy_row".into());
    }
    let value = entry["value"].as_object().ok_or("invalid_legacy_row")?;
    if value.len() != 1 {
        return Err("invalid_legacy_row".into());
    }
    Ok(value.values().next())
}

fn legacy_row(row: &Value, observations: &HashMap<String, String>) -> Result<Meaning, String> {
    let row = row.as_object().ok_or("invalid_legacy_row")?;
    if !exact(row, &["kind", "schema", "name", "values"])
        || row["kind"] != json!("set")
        || row["schema"] != json!(2)
    {
        return Err("invalid_legacy_row".into());
    }
    let name = opaque(row.get("name")).ok_or("invalid_legacy_row")?;
    let parts: Vec<&str> = name.split(':').collect();
    if parts.len() != 5 || parts[0] != "download" || !matches!(parts[1], "movie" | "tv") {
        return Err("invalid_legacy_row".into());
    }
    let values = row["values"].as_object().ok_or("invalid_legacy_row")?;
    for entry in values.values() {
        let entry = entry.as_object().ok_or("invalid_legacy_row")?;
        if !exact(entry, &["value", "at"])
            || entry["value"].as_object().is_none_or(|value| {
                value.len() != 1
                    || !value
                        .keys()
                        .all(|kind| matches!(kind.as_str(), "bool" | "int" | "string" | "strings"))
            })
        {
            return Err("invalid_legacy_row".into());
        }
        let stamp = entry["at"].as_array().ok_or("invalid_legacy_row")?;
        if stamp.len() != 3 || timestamp(stamp.first()).is_none() {
            return Err("invalid_legacy_row".into());
        }
    }
    let target = if parts[1] == "movie" {
        json!({"kind":"film", "ref":format!("legacy-content:movie:{}", parts[2])})
    } else {
        json!({"kind":"episode", "ref":format!("legacy-content:{}", parts[1..].join(":"))})
    };
    let release = stamped(values, "release")?.and_then(Value::as_str);
    let release_identity = match release {
        Some(release) => {
            let release: Value = serde_json::from_str(release).map_err(|_| "invalid_legacy_row")?;
            Some(
                opaque(
                    release
                        .as_object()
                        .and_then(|release| release.get("identity")),
                )
                .ok_or("invalid_legacy_row")?
                .to_owned(),
            )
        }
        None => None,
    };
    let exhausted = stamped(values, "exhausted")?.and_then(Value::as_bool) == Some(true);
    let announced = stamped(values, "announced")?.and_then(Value::as_bool) == Some(true);
    let (state, requested_at) = match stamped(values, "queuedAt")? {
        None => {
            if stamped(values, "removed")?.and_then(Value::as_bool) != Some(true) {
                return Err("invalid_legacy_row".into());
            }
            let stamp = values["removed"]["at"]
                .as_array()
                .ok_or("invalid_legacy_row")?;
            (
                "cancelled",
                timestamp(stamp.first()).ok_or("invalid_legacy_row")?,
            )
        }
        Some(queued) => {
            let queued = timestamp(Some(queued)).ok_or("invalid_legacy_row")?;
            if release.is_none() && !exhausted {
                return Err("invalid_legacy_row".into());
            }
            let observed = observations.get(name).map(String::as_str);
            let state = if exhausted && release.is_none() {
                "wanted"
            } else if announced || observed == Some("ready") {
                "completed"
            } else if observed == Some("preparing") {
                "active"
            } else {
                "queued"
            };
            (state, queued)
        }
    };
    Ok(Meaning {
        source_name: name.to_owned(),
        request_key: format!("direct:{name}"),
        target,
        state,
        requested_at,
        release_identity,
        work_key: None,
    })
}

fn validate_lease(value: &Value) -> Result<(), String> {
    let row = value.as_object().ok_or("invalid_legacy_lease")?;
    if !exact(row, &["kind", "schema", "name", "values"])
        || row["kind"] != json!("set")
        || row["schema"] != json!(2)
        || row["name"] != json!("download-lease")
    {
        return Err("invalid_legacy_lease".into());
    }
    let values = row["values"].as_object().ok_or("invalid_legacy_lease")?;
    if !exact(values, &["lease"])
        || values["lease"]["value"]["strings"]
            .as_array()
            .is_none_or(|values| values.len() != 2)
        || values["lease"]["at"]
            .as_array()
            .is_none_or(|values| values.len() != 3)
    {
        return Err("invalid_legacy_lease".into());
    }
    Ok(())
}

fn job_actions(state: &str) -> Value {
    match state {
        "queued" | "wanted" | "active" => json!(["cancel"]),
        "failed" => json!(["retry", "cancel"]),
        _ => json!([]),
    }
}

/// Convert the final frozen library-v4 queue to Hearth jobs v1 in one deterministic candidate graph.
/// Release identity is used only to partition private work and is absent from the returned neutral records.
pub fn convert(input: &Value) -> Result<Value, String> {
    let conversion = input.as_object().ok_or(INVALID)?;
    let marker = conversion
        .get("marker")
        .and_then(Value::as_object)
        .ok_or(INVALID)?;
    if marker.get("phase") != Some(&json!("freezing"))
        || marker.get("conversion") != Some(&json!({"state":"pending"}))
    {
        return Err(INVALID.into());
    }
    let fences = marker
        .get("fences")
        .and_then(Value::as_object)
        .ok_or(INVALID)?;
    if fences.is_empty()
        || fences
            .values()
            .any(|fence| fence["state"] != json!("acknowledged"))
    {
        return Err("legacy_fence_not_acknowledged".into());
    }
    validate_lease(conversion.get("legacyLeaseRow").ok_or(INVALID)?)?;
    let cutover = opaque(marker.get("cutoverId")).ok_or(INVALID)?;
    let activated = timestamp(conversion.get("activatedAt")).ok_or(INVALID)?;
    let revision = opaque(conversion.get("legacySnapshotRevision")).ok_or(INVALID)?;
    let minimum = timestamp(marker.get("minimumClientGeneration")).ok_or(INVALID)?;
    let mut observations = HashMap::new();
    for receipt in conversion
        .get("probeReceipts")
        .and_then(Value::as_array)
        .ok_or(INVALID)?
    {
        let receipt = receipt.as_object().ok_or("invalid_probe_receipt")?;
        if !exact(receipt, &["rowName", "operationId", "observedAt", "answer"])
            || opaque(receipt.get("operationId")).is_none()
            || timestamp(receipt.get("observedAt")).is_none()
        {
            return Err("invalid_probe_receipt".into());
        }
        let row = opaque(receipt.get("rowName")).ok_or("invalid_probe_receipt")?;
        let answer = receipt["answer"]["kind"]
            .as_str()
            .filter(|answer| matches!(*answer, "preparing" | "ready"))
            .ok_or("invalid_probe_receipt")?;
        if observations
            .insert(row.to_owned(), answer.to_owned())
            .is_some()
        {
            return Err("invalid_probe_receipt".into());
        }
    }
    let mut rows = conversion
        .get("legacyRows")
        .and_then(Value::as_array)
        .ok_or(INVALID)?
        .iter()
        .collect::<Vec<_>>();
    rows.sort_by_key(|row| row["name"].as_str().unwrap_or_default());
    let mut meanings = Vec::with_capacity(rows.len());
    let mut work_states: Vec<(String, &'static str)> = Vec::new();
    for row in rows {
        let mut meaning = legacy_row(row, &observations)?;
        if matches!(meaning.state, "queued" | "active") {
            let identity = meaning
                .release_identity
                .as_deref()
                .ok_or("active_legacy_work_missing_release")?;
            let key = format!("release:{identity}");
            if let Some((_, state)) = work_states.iter_mut().find(|(known, _)| known == &key) {
                if meaning.state == "active" {
                    *state = "active";
                }
            } else {
                work_states.push((key.clone(), meaning.state));
            }
            meaning.work_key = Some(key);
        }
        meanings.push(meaning);
    }
    let mut works = Vec::new();
    let mut adoptions = Vec::new();
    let mut adoption_by_work = HashMap::new();
    for (key, state) in &work_states {
        let work_id = deterministic_id("work", cutover, key);
        works.push(json!({"workId":work_id, "state":state}));
        if *state == "active" {
            let adoption_id = deterministic_id("adopt", cutover, key);
            adoption_by_work.insert(work_id.clone(), adoption_id.clone());
            adoptions.push(json!({
                "adoptionId":adoption_id,
                "workId":work_id,
                "state":"pending",
                "operationId":deterministic_id("op", cutover, key),
            }));
        }
    }
    let mut requests = Vec::new();
    let mut references = Vec::new();
    let mut jobs = Vec::new();
    let mut work_references = Vec::new();
    let mut receipts = Vec::new();
    for meaning in &meanings {
        let request_id = deterministic_id("req", cutover, &meaning.request_key);
        let reference_id = deterministic_id("ref", cutover, &meaning.source_name);
        let job_id = deterministic_id("job", cutover, &meaning.source_name);
        let status = if matches!(meaning.state, "completed" | "cancelled") {
            meaning.state
        } else {
            "active"
        };
        requests.push(json!({
            "requestId":request_id,
            "kind":meaning.target["kind"],
            "target":meaning.target,
            "status":status,
            "requestedAt":meaning.requested_at,
        }));
        references.push(json!({
            "referenceId":reference_id,
            "requestId":request_id,
            "jobId":job_id,
            "status":status,
        }));
        jobs.push(json!({
            "jobId":job_id,
            "target":meaning.target,
            "state":meaning.state,
            "attempt":1,
            "actions":job_actions(meaning.state),
            "createdAt":meaning.requested_at,
            "updatedAt":activated,
        }));
        let (work_id, work_reference_id, adoption_id) = if let Some(key) = &meaning.work_key {
            let work_id = deterministic_id("work", cutover, key);
            let work_reference_id = deterministic_id("wref", cutover, &meaning.source_name);
            work_references.push(json!({
                "workReferenceId":work_reference_id,
                "workId":work_id,
                "jobId":job_id,
                "status":"active",
            }));
            let adoption_id = adoption_by_work.get(&work_id).cloned();
            (Some(work_id), Some(work_reference_id), adoption_id)
        } else {
            (None, None, None)
        };
        receipts.push(json!({
            "sourceName":meaning.source_name,
            "sourceRevision":revision,
            "classification":meaning.state,
            "requestId":request_id,
            "referenceId":reference_id,
            "jobId":job_id,
            "workId":work_id,
            "workReferenceId":work_reference_id,
            "adoptionId":adoption_id,
        }));
    }
    let receipt_hash = hex(&Sha256::digest(crate::library_v4::jcs::jcs(&Value::Array(
        receipts.clone(),
    ))));
    Ok(json!({
        "marker":{
            "cutoverId":cutover,
            "phase":"active",
            "minimumClientGeneration":minimum,
            "legacySnapshotRevision":revision,
            "fences":fences,
            "conversion":{"state":"committed", "receiptHash":receipt_hash},
            "activatedAt":activated,
        },
        "requests":requests,
        "references":references,
        "jobs":jobs,
        "works":works,
        "workReferences":work_references,
        "adoptions":adoptions,
        "migrationReceipts":receipts,
    }))
}

/// The coordinated generation/phase gate, including permanent retirement of legacy mutations.
pub fn gate(input: &Value) -> Result<Value, String> {
    let input = input.as_object().ok_or(INVALID)?;
    let client = input
        .get("client")
        .and_then(Value::as_object)
        .ok_or(INVALID)?;
    let generation = timestamp(client.get("generation")).ok_or(INVALID)?;
    let minimum = timestamp(input.get("minimumClientGeneration")).ok_or(INVALID)?;
    let kind = client.get("kind").and_then(Value::as_str).ok_or(INVALID)?;
    if !matches!(kind, "web" | "native") {
        return Err(INVALID.into());
    }
    if generation < minimum {
        return Ok(if kind == "web" {
            json!({"status":426, "body":{"error":"client_reload_required", "minimumClientGeneration":minimum, "reload":true}})
        } else {
            json!({"status":426, "body":{"error":"client_update_required", "minimumClientGeneration":minimum}})
        });
    }
    let mutation = input
        .get("mutation")
        .and_then(Value::as_bool)
        .ok_or(INVALID)?;
    let phase = input.get("phase").and_then(Value::as_str).ok_or(INVALID)?;
    let route = input.get("route").and_then(Value::as_str).ok_or(INVALID)?;
    if mutation && phase == "freezing" {
        return Ok(json!({"status":503, "body":{"error":"jobs_cutover_in_progress"}}));
    }
    if mutation
        && phase == "active"
        && matches!(
            route,
            "wanted_replace" | "legacy_queue_write" | "legacy_provider_control"
        )
    {
        return Ok(json!({"status":410, "body":{"error":"legacy_jobs_retired"}}));
    }
    Ok(json!({"status":200, "body":{"admitted":true}}))
}

/// Release one cancelled job's private work reference and decide whether the shared provider work has no owners.
pub fn release_work(input: &Value) -> Result<Value, String> {
    let input = input.as_object().ok_or(INVALID)?;
    let job_id = opaque(input.get("jobId")).ok_or(INVALID)?;
    let mut references = input
        .get("workReferences")
        .and_then(Value::as_array)
        .ok_or(INVALID)?
        .clone();
    let selected = references
        .iter_mut()
        .find(|reference| {
            reference["jobId"].as_str() == Some(job_id) && reference["status"] == json!("active")
        })
        .ok_or("work_reference_not_active")?;
    let selected = selected.as_object_mut().ok_or(INVALID)?;
    let work_id = opaque(selected.get("workId")).ok_or(INVALID)?.to_owned();
    let reference_id = opaque(selected.get("workReferenceId"))
        .ok_or(INVALID)?
        .to_owned();
    selected.insert("status".into(), json!("released"));
    let mut active: Vec<&str> = references
        .iter()
        .filter(|reference| {
            reference["workId"].as_str() == Some(&work_id) && reference["status"] == json!("active")
        })
        .filter_map(|reference| reference["workReferenceId"].as_str())
        .collect();
    active.sort_unstable();
    Ok(json!({
        "workReferences":references,
        "result":{
            "releasedWorkReference":reference_id,
            "cancelProviderWork":active.is_empty(),
            "remainingActiveWorkReferences":active,
        }
    }))
}
