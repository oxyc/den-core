//! Hearth's provider execution policy, apart from `den-sync` so no client binding can link it: the retired
//! library-v4 download queue (den-spec library-v4 §17) with its release ranking and racing, and the one-time
//! conversion of that queue to Hearth jobs v1 (den-spec `wire/hearth-jobs-v1.md`).
//!
//! Pure, as `den-sync` is: no clocks, storage, network, credentials, or async runtime. `evaluate` answers in
//! `den-sync`'s versioned JSON envelope.

mod downloads;
mod jobs;

pub use downloads::{
    download_cancel_safe, download_escalate, download_merge, download_next, download_prune,
    download_retry, download_status, rank_releases, RaceState,
};
pub use jobs::{
    convert as hearth_jobs_convert, gate as hearth_jobs_gate, release_work as hearth_jobs_release,
};

use serde::de::{DeserializeOwned, MapAccess, Visitor};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::fmt;

const INVALID: &str = "invalid_request";

/// One op, `{"op": "<name>", <its fields>...}`, answered as `{"version": 1, "ok": ...}` or
/// `{"version": 1, "error": ...}`. Ops other than this crate's are `invalid_request`.
pub fn evaluate(input: &str) -> String {
    match run(input) {
        Ok(value) => json!({ "version": 1, "ok": value }).to_string(),
        Err(error) => json!({ "version": 1, "error": error }).to_string(),
    }
}

fn run(input: &str) -> Result<Value, String> {
    let mut fields = serde_json::from_str::<RequestFields>(input)
        .map_err(|_| INVALID)?
        .0;
    let op: String = take(&mut fields, "op")?;
    match op.as_str() {
        "download_merge" => download_merge(&take(&mut fields, "a")?, &take(&mut fields, "b")?),
        "download_status" => {
            let answer = optional::<Value>(&mut fields, "answer")?;
            let clock = optional::<Value>(&mut fields, "clock")?;
            download_status(
                &take(&mut fields, "row")?,
                answer.as_ref(),
                clock.as_ref(),
                take(&mut fields, "now")?,
            )
        }
        "download_next" => download_next(
            &take(&mut fields, "row")?,
            &default::<Vec<Value>>(&mut fields, "releases")?,
            &take::<String>(&mut fields, "resolution")?,
            default(&mut fields, "complete")?,
        ),
        "download_retry" => download_retry(&take(&mut fields, "row")?, take(&mut fields, "now")?),
        "download_cancel_safe" => download_cancel_safe(
            &take(&mut fields, "row")?,
            &default::<Vec<Value>>(&mut fields, "rows")?,
            optional::<String>(&mut fields, "identity")?.as_deref(),
        ),
        "download_escalate" => {
            let releases: Vec<Value> = default(&mut fields, "releases")?;
            let original = optional::<String>(&mut fields, "original")?;
            let preferred = optional::<String>(&mut fields, "preferred")?;
            let tried: Vec<String> = default(&mut fields, "tried")?;
            let in_flight: Vec<Value> = default(&mut fields, "in_flight")?;
            download_escalate(
                &releases,
                original.as_deref(),
                preferred.as_deref(),
                &tried,
                &in_flight,
                &RaceState {
                    stage: default(&mut fields, "stage")?,
                    stage_at: take(&mut fields, "stage_at")?,
                    started_at: take(&mut fields, "started_at")?,
                    capped_at: optional(&mut fields, "capped_at")?,
                },
                take(&mut fields, "now")?,
            )
        }
        "download_prune" => download_prune(
            &take::<Vec<Value>>(&mut fields, "rows")?,
            &default(&mut fields, "states")?,
            &default(&mut fields, "watched")?,
            take(&mut fields, "now")?,
        ),
        "rank_releases" => {
            let original = optional::<String>(&mut fields, "original")?;
            let preferred = optional::<String>(&mut fields, "preferred")?;
            Ok(rank_releases(
                &take::<Vec<Value>>(&mut fields, "releases")?,
                original.as_deref(),
                preferred.as_deref(),
                &default::<Vec<String>>(&mut fields, "tried")?,
            ))
        }
        "hearth_jobs_convert" => hearth_jobs_convert(&take(&mut fields, "conversion")?),
        "hearth_jobs_gate" => hearth_jobs_gate(&take(&mut fields, "input")?),
        "hearth_jobs_release" => hearth_jobs_release(&take(&mut fields, "input")?),
        _ => Err(INVALID.into()),
    }
}

fn take<T: DeserializeOwned>(fields: &mut Map<String, Value>, name: &str) -> Result<T, String> {
    serde_json::from_value(fields.remove(name).ok_or(INVALID)?).map_err(|_| INVALID.into())
}

fn optional<T: DeserializeOwned>(
    fields: &mut Map<String, Value>,
    name: &str,
) -> Result<Option<T>, String> {
    match fields.remove(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => serde_json::from_value(value)
            .map(Some)
            .map_err(|_| INVALID.into()),
    }
}

fn default<T: DeserializeOwned + Default>(
    fields: &mut Map<String, Value>,
    name: &str,
) -> Result<T, String> {
    match fields.remove(name) {
        None => Ok(T::default()),
        Some(value) => serde_json::from_value(value).map_err(|_| INVALID.into()),
    }
}

/// A request's fields. A field named twice is refused, as `den-sync`'s boundary refuses it.
struct RequestFields(Map<String, Value>);

impl<'de> Deserialize<'de> for RequestFields {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct FieldsVisitor;

        impl<'de> Visitor<'de> for FieldsVisitor {
            type Value = RequestFields;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a request object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut input: A) -> Result<Self::Value, A::Error> {
                let mut fields = Map::new();
                while let Some((name, value)) = input.next_entry::<String, Value>()? {
                    if fields.insert(name, value).is_some() {
                        return Err(serde::de::Error::custom("duplicate request field"));
                    }
                }
                Ok(RequestFields(fields))
            }
        }

        deserializer.deserialize_map(FieldsVisitor)
    }
}
