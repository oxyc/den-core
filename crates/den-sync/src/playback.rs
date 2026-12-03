//! Provider-neutral playback-session controls from den-spec playback-sessions-v1.

use serde_json::{json, Map, Value};

const INVALID: &str = "invalid_playback_session";

fn text(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

fn timestamp(value: Option<&Value>) -> Option<u64> {
    value
        .and_then(Value::as_u64)
        .filter(|value| *value <= crate::wire::MAX_SAFE_INTEGER)
}

fn locale(value: &str) -> bool {
    let mut parts = value.split('-');
    parts.next().is_some_and(|part| {
        (2..=8).contains(&part.len()) && part.chars().all(|c| c.is_ascii_alphabetic())
    }) && parts.all(|part| {
        (1..=8).contains(&part.len()) && part.chars().all(|c| c.is_ascii_alphanumeric())
    })
}

fn grants(input: &Map<String, Value>) -> Result<Vec<&str>, String> {
    input
        .get("grants")
        .and_then(Value::as_array)
        .ok_or_else(|| INVALID.to_string())?
        .iter()
        .map(|grant| text(Some(grant)).ok_or_else(|| INVALID.to_string()))
        .collect()
}

/// Decide the controls for one neutral failure. Provider detail remains only in localized `displayText`.
pub fn failure_controls(input: &Map<String, Value>) -> Result<Value, String> {
    let now = timestamp(input.get("now")).ok_or(INVALID)?;
    if text(input.get("interfaceLocale")).is_none_or(|value| !locale(value)) {
        return Err(INVALID.into());
    }
    let target =
        text(input.get("target")).filter(|target| matches!(*target, "preparation" | "session"));
    let target = target.ok_or(INVALID)?;
    let failure = input
        .get("failure")
        .and_then(Value::as_object)
        .ok_or(INVALID)?;
    // Unknown codes have the same neutral control behavior as `failed`; clients never parse provider detail.
    if text(failure.get("code")).is_none() {
        return Err(INVALID.into());
    }
    let scope = text(failure.get("scope"));
    if scope.is_none() || text(failure.get("displayText")).is_none() {
        return Err(INVALID.into());
    }
    let scope = scope.unwrap();
    let known_scope = matches!(scope, "source" | "session" | "service");
    let retry_at = failure
        .get("retryAt")
        .map(|value| timestamp(Some(value)).ok_or(INVALID))
        .transpose()?;
    let grants = grants(input)?;
    let mut actions = Vec::new();
    if grants.contains(&"close") {
        actions.push("close");
    }
    if target == "session" && scope == "source" && grants.contains(&"replace") {
        actions.push("replace");
    }
    if known_scope && grants.contains(&"retry") && retry_at.is_none_or(|at| now >= at) {
        actions.push("retry");
    }
    Ok(json!({
        "allowedActions":actions,
        "retryAllowedAt":known_scope.then_some(retry_at).flatten(),
        "structuredProvider":false,
    }))
}
