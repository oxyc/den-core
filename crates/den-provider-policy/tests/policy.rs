use den_provider_policy::{
    download_prune, evaluate, hearth_jobs_convert, hearth_jobs_gate, hearth_jobs_release,
};
use serde_json::{json, Value};
use std::path::PathBuf;

fn cases() -> Vec<Value> {
    let fixture: Value =
        serde_json::from_str(include_str!("fixtures/provider-policy-v1.json")).unwrap();
    fixture["cases"].as_array().unwrap().clone()
}

/// den-spec's Hearth jobs v1 vectors. `den-sync` holds them, since it validates the vectors' neutral client records.
fn jobs_vectors() -> Value {
    serde_json::from_str(include_str!(
        "../../den-sync/tests/fixtures/hearth-jobs-v1.json"
    ))
    .unwrap()
}

fn request(value: &Value) -> Value {
    serde_json::from_str(&evaluate(&value.to_string())).unwrap()
}

#[test]
fn provider_policy_contract() {
    let cases = cases();
    assert!(!cases.is_empty());
    for case in &cases {
        let result = request(&case["request"]);
        assert_eq!(result["version"], 1);
        if case.get("error").is_some() {
            assert_eq!(result["error"], case["error"], "{}", case["name"]);
            assert!(result.get("ok").is_none());
        } else {
            assert_eq!(result["ok"], case["ok"], "{}", case["name"]);
            assert!(result.get("error").is_none());
        }
    }
}

fn spec_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("DEN_SPEC_DIR") {
        let dir = PathBuf::from(dir).join("vectors");
        return dir.is_dir().then_some(dir);
    }
    let sibling = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../den-spec/vectors")
        .canonicalize()
        .ok()?;
    sibling.is_dir().then_some(sibling)
}

/// den-spec's download queue vectors (library-v4 §17), apart from the download-lease merge `den-sync` answers, are
/// `fixtures/provider-policy-v1.json`, case for case: the spec and this crate's contract can't drift apart.
#[test]
fn den_spec_download_vectors() {
    let Some(dir) = spec_dir() else {
        if std::env::var("DEN_SPEC_OPTIONAL").as_deref() == Ok("1") {
            eprintln!("SKIP: den-spec absent and DEN_SPEC_OPTIONAL=1");
            return;
        }
        panic!("den-spec/vectors not found — check out den-spec beside this repo, set DEN_SPEC_DIR, or set DEN_SPEC_OPTIONAL=1 to skip deliberately.");
    };
    let text = std::fs::read_to_string(dir.join("library-v4-downloads.json"))
        .expect("den-spec/vectors/library-v4-downloads.json");
    let file: Value = serde_json::from_str(&text).unwrap();
    let spec: Vec<&Value> = file["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|case| case["request"]["a"]["name"] != json!("download-lease"))
        .collect();
    let ours = cases();
    assert_eq!(
        spec.len(),
        ours.len(),
        "den-spec and the fixture hold different cases"
    );
    for (spec, ours) in spec.into_iter().zip(&ours) {
        assert_eq!(spec, ours, "{}", spec["name"]);
    }
}

/// Every client binding answers through `den-sync`, which has none of these ops.
#[test]
fn den_sync_answers_no_provider_op() {
    for case in cases() {
        let answer: Value =
            serde_json::from_str(&den_sync::evaluate(&case["request"].to_string())).unwrap();
        assert_eq!(
            answer,
            json!({"version": 1, "error": "invalid_request"}),
            "{}",
            case["name"]
        );
    }
    for op in [
        "hearth_jobs_convert",
        "hearth_jobs_gate",
        "hearth_jobs_release",
    ] {
        let answer: Value = serde_json::from_str(&den_sync::evaluate(
            &json!({"op": op, "conversion": {}, "input": {}}).to_string(),
        ))
        .unwrap();
        assert_eq!(answer["error"], "invalid_request", "{op}");
    }
}

#[test]
fn a_request_is_one_object_naming_its_op() {
    let refused = json!({"version": 1, "error": "invalid_request"});
    for input in [
        "",
        "[]",
        r#"{"op":"merge","a":{},"b":{}}"#,
        r#"{"op":"download_retry","row":{},"now":0,"now":0}"#,
        r#"{"row":{},"now":0}"#,
    ] {
        assert_eq!(
            serde_json::from_str::<Value>(&evaluate(input)).unwrap(),
            refused,
            "{input}"
        );
    }
}

/// Past 100 live downloads the oldest are pruned, whatever their state.
#[test]
fn download_prune_caps_live_rows() {
    let rows: Vec<Value> = (0..103)
        .map(|i: i64| {
            let at = json!([1000 + i, 0, "aaaaaaaaaaaaaaaa"]);
            json!({"kind": "set", "schema": 2, "name": format!("download:movie:{}:-1:-1", i + 1), "values": {
                "release": {"value": {"string": "{\"identity\":\"x\"}"}, "at": at},
                "queuedAt": {"value": {"int": 1000 + i}, "at": at}}})
        })
        .collect();
    let pruned = download_prune(
        &rows,
        &serde_json::Map::new(),
        &serde_json::Map::new(),
        10_000,
    )
    .unwrap();
    assert_eq!(
        pruned["remove"],
        json!([
            "download:movie:1:-1:-1",
            "download:movie:2:-1:-1",
            "download:movie:3:-1:-1"
        ])
    );
}

/// A ready row outlives any age at all once it has no watched state behind it — den#202's owner-reported
/// bug was `download_prune` aging a ready row out on a timer, which clears it from the Downloads page before
/// anyone has actually watched the episode or film it fetched.
#[test]
fn download_prune_keeps_a_ready_unwatched_row_at_any_age() {
    let at = json!([0, 0, "aaaaaaaaaaaaaaaa"]);
    let row = json!({"kind": "set", "schema": 2, "name": "download:movie:1:-1:-1", "values": {
        "release": {"value": {"string": "{\"identity\":\"x\"}"}, "at": at},
        "queuedAt": {"value": {"int": 0}, "at": at},
        "announced": {"value": {"bool": true}, "at": at}}});
    // A hundred years past queuedAt: the old two-day ready TTL would have pruned this long ago.
    let now = 100 * 365 * 86_400_000;
    let pruned = download_prune(
        &[row],
        &serde_json::Map::new(),
        &serde_json::Map::new(),
        now,
    )
    .unwrap();
    assert_eq!(pruned["remove"], json!([]));
}

/// The same row remains for two days after landing once watched, so Downloads confirms what completed, then ages
/// out. `watched` is its own episode or film, never the series' standing (the caller's job).
#[test]
fn download_prune_keeps_recent_ready_history_then_drops_it() {
    let at = json!([0, 0, "aaaaaaaaaaaaaaaa"]);
    let row = json!({"kind": "set", "schema": 2, "name": "download:tv:1399:2:3", "values": {
        "release": {"value": {"string": "{\"identity\":\"x\"}"}, "at": at},
        "queuedAt": {"value": {"int": 0}, "at": at},
        "announced": {"value": {"bool": true}, "at": at}}});
    let mut watched = serde_json::Map::new();
    watched.insert("download:tv:1399:2:3".into(), json!(true));
    let recent = download_prune(
        std::slice::from_ref(&row),
        &serde_json::Map::new(),
        &watched,
        2 * 86_400_000,
    )
    .unwrap();
    assert_eq!(recent["remove"], json!([]));
    let pruned = download_prune(
        &[row],
        &serde_json::Map::new(),
        &watched,
        2 * 86_400_000 + 1,
    )
    .unwrap();
    assert_eq!(pruned["remove"], json!(["download:tv:1399:2:3"]));
}

#[test]
fn download_prune_never_expires_an_unfinished_request() {
    let at = json!([0, 0, "aaaaaaaaaaaaaaaa"]);
    let row = json!({"kind": "set", "schema": 2, "name": "download:tv:1399:2:1", "values": {
        "release": {"value": {"string": "{\"identity\":\"x\"}"}, "at": at},
        "queuedAt": {"value": {"int": 0}, "at": at},
        "exhausted": {"value": {"bool": true}, "at": at}}});
    let states =
        serde_json::Map::from_iter([("download:tv:1399:2:1".into(), json!("no_working_release"))]);
    let pruned = download_prune(
        &[row],
        &states,
        &serde_json::Map::new(),
        100 * 365 * 86_400_000,
    )
    .unwrap();
    assert_eq!(pruned["remove"], json!([]));
}

#[test]
fn durable_queue_conversion_matches_the_spec_and_discards_scheduler_state() {
    let vectors = jobs_vectors();
    let conversion = &vectors["conversion"];
    let converted = hearth_jobs_convert(conversion).unwrap();
    assert_eq!(converted, conversion["expected"]);

    let encoded = converted.to_string();
    for transient in [
        "release",
        "identity",
        "url",
        "tried",
        "candidates",
        "retries",
        "race",
        "reannounced",
        "progress",
        "seeds",
        "peers",
    ] {
        assert!(
            !encoded.contains(&format!("\"{transient}\"")),
            "{transient}"
        );
    }

    let mut reordered = conversion.clone();
    reordered["legacyRows"].as_array_mut().unwrap().reverse();
    assert_eq!(hearth_jobs_convert(&reordered).unwrap(), converted);
}

#[test]
fn the_cutover_gate_passes_the_spec_vectors() {
    let vectors = jobs_vectors();
    for case in vectors["compatibility"].as_array().unwrap() {
        let mut input = case.clone();
        input["minimumClientGeneration"] = vectors["minimumClientGeneration"].clone();
        assert_eq!(
            hearth_jobs_gate(&input).unwrap(),
            case["expected"],
            "{}",
            case["name"]
        );
    }
}

#[test]
fn shared_provider_work_releases_only_after_its_last_job() {
    let vectors = jobs_vectors();
    let shared = &vectors["sharedWorkCancellation"];
    let mut references = shared["workReferences"].clone();
    for cancellation in shared["cancellations"].as_array().unwrap() {
        let answer = hearth_jobs_release(&json!({
            "jobId":cancellation["jobId"],
            "workReferences":references,
        }))
        .unwrap();
        assert_eq!(answer["result"], cancellation["expected"]);
        references = answer["workReferences"].clone();
    }
}
