use den_sync::{
    hearth_jobs_convert, hearth_jobs_gate, hearth_jobs_release, jobs_project,
    playback_failure_controls, source_project,
};
use serde_json::{json, Value};

fn jobs_vectors() -> Value {
    serde_json::from_str(include_str!("fixtures/hearth-jobs-v1.json")).unwrap()
}

fn source_vectors() -> Value {
    serde_json::from_str(include_str!("fixtures/source-presentation-v1.json")).unwrap()
}

fn playback_vectors() -> Value {
    serde_json::from_str(include_str!("fixtures/playback-sessions-v1.json")).unwrap()
}

#[test]
fn neutral_job_records_pass_the_spec_vectors() {
    let vectors = jobs_vectors();
    let records = json!({
        "requests": vectors["conversion"]["expected"]["requests"],
        "references": vectors["conversion"]["expected"]["references"],
        "jobs": vectors["conversion"]["expected"]["jobs"],
    });
    assert_eq!(jobs_project(&records).unwrap(), records);

    for job in vectors["recordCases"].as_array().unwrap() {
        let records = json!({"requests":[], "references":[], "jobs":[job]});
        assert_eq!(jobs_project(&records).unwrap(), records);
    }
}

#[test]
fn neutral_job_records_reject_unknown_states_without_changing_v1_actions() {
    for (state, actions) in [
        ("queued", json!(["cancel"])),
        ("wanted", json!(["cancel"])),
        ("active", json!(["cancel"])),
        ("failed", json!(["retry", "cancel"])),
        ("completed", json!([])),
        ("cancelled", json!([])),
    ] {
        let records = json!({"requests":[], "references":[], "jobs":[{
            "jobId":"job-a", "target":{"kind":"film", "ref":"content-a"},
            "state":state, "attempt":1, "actions":actions, "createdAt":1, "updatedAt":1
        }]});
        assert_eq!(jobs_project(&records).unwrap(), records, "{state}");
    }

    let unknown = json!({"requests":[], "references":[], "jobs":[{
        "jobId":"job-a", "target":{"kind":"film", "ref":"content-a"},
        "state":"future_state", "attempt":1, "actions":["invalid"],
        "createdAt":1, "updatedAt":1
    }]});
    assert_eq!(jobs_project(&unknown), Err("invalid_hearth_jobs".into()));
}

#[test]
fn source_projection_passes_the_spec_vectors_and_keeps_only_neutral_control() {
    let vectors = source_vectors();
    for case in vectors["cases"].as_array().unwrap() {
        for (stream, expected) in case["response"]["streams"]
            .as_array()
            .unwrap()
            .iter()
            .zip(case["expected"].as_array().unwrap())
        {
            let mut expected = expected.clone();
            if let Some(id) = stream["denSource"].get("sourceOptionId") {
                expected["sourceOptionId"] = id.clone();
            }
            assert_eq!(
                source_project(stream).unwrap(),
                expected,
                "{}",
                case["name"]
            );
        }
    }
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

#[test]
fn playback_failures_use_only_neutral_scope_actions_and_retry_time() {
    let vectors = playback_vectors();
    for case in vectors["failureCases"].as_array().unwrap() {
        assert_eq!(
            playback_failure_controls(case.as_object().unwrap()).unwrap(),
            case["expected"],
            "{}",
            case["name"]
        );
    }
}

fn failure_input(code: &str, scope: &str) -> Value {
    json!({
        "target":"session",
        "interfaceLocale":"en-US",
        "now":20,
        "failure":{
            "code":code,
            "displayText":"Playback failed.",
            "retryAt":10,
            "scope":scope
        },
        "grants":["close", "replace", "retry"]
    })
}

#[test]
fn unknown_playback_failure_code_is_treated_as_failed() {
    let expected =
        playback_failure_controls(failure_input("failed", "source").as_object().unwrap()).unwrap();
    assert_eq!(
        playback_failure_controls(
            failure_input("future_failure", "source")
                .as_object()
                .unwrap()
        )
        .unwrap(),
        expected
    );
}

#[test]
fn unknown_playback_failure_scope_degrades_to_close_only() {
    assert_eq!(
        playback_failure_controls(failure_input("failed", "future_scope").as_object().unwrap())
            .unwrap(),
        json!({
            "allowedActions":["close"],
            "retryAllowedAt":null,
            "structuredProvider":false
        })
    );
}

#[test]
fn known_playback_failure_controls_remain_scope_and_time_based() {
    let input = failure_input("temporarily_unavailable", "source");
    assert_eq!(
        playback_failure_controls(input.as_object().unwrap()).unwrap(),
        json!({
            "allowedActions":["close", "replace", "retry"],
            "retryAllowedAt":10,
            "structuredProvider":false
        })
    );
}
