//! den-spec content-identity-v1 vectors through the shared native/Web JSON boundary.

use den_sync::{evaluate, evaluate_core};
use serde_json::{json, Value};
use std::path::PathBuf;

const D: &str = "a1b2c3d4e5f60718";

fn call(request: Value) -> Value {
    let text = request.to_string();
    let native: Value = serde_json::from_str(&evaluate(&text)).unwrap();
    let web: Value = serde_json::from_str(&evaluate_core(&text)).unwrap();
    assert_eq!(native, web, "bindings disagreed for {request}");
    assert!(native.get("error").is_none(), "{request} -> {native}");
    native["ok"].clone()
}

fn spec_vector(name: &str) -> Option<Value> {
    let directory = std::env::var("DEN_SPEC_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../den-spec"));
    let path = directory.join("vectors").join(name);
    match std::fs::read_to_string(&path) {
        Ok(text) => Some(serde_json::from_str(&text).expect("den-spec vector JSON")),
        Err(_) if std::env::var("DEN_SPEC_OPTIONAL").as_deref() == Ok("1") => None,
        Err(error) => panic!(
            "{}: {error} — check out current den-spec beside this repo, set DEN_SPEC_DIR, or set DEN_SPEC_OPTIONAL=1",
            path.display()
        ),
    }
}

fn addon(authority: char, id: &str) -> Value {
    json!({
        "namespace": format!("addon:{}", authority.to_string().repeat(32)),
        "type": "series",
        "id": id,
    })
}

#[test]
fn spec_identity_keys_and_duplicate_addon_ids_are_pinned() {
    let movie = json!({"namespace":"tmdb","type":"movie","id":"550"});
    assert_eq!(
        call(json!({"op":"identity_key_v1","kind":"content","identity":movie})),
        "c1:eyJpZCI6IjU1MCIsIm5hbWVzcGFjZSI6InRtZGIiLCJ0eXBlIjoibW92aWUifQ"
    );
    let episode = json!({
        "content":{"namespace":"tmdb","type":"tv","id":"1399"},
        "id":"episode:1:2"
    });
    assert_eq!(
        call(json!({"op":"identity_key_v1","kind":"video","identity":episode})),
        "v1:eyJjb250ZW50Ijp7ImlkIjoiMTM5OSIsIm5hbWVzcGFjZSI6InRtZGIiLCJ0eXBlIjoidHYifSwiaWQiOiJlcGlzb2RlOjE6MiJ9"
    );
    let first =
        call(json!({"op":"identity_key_v1","kind":"content","identity":addon('2', "shared")}));
    let second =
        call(json!({"op":"identity_key_v1","kind":"content","identity":addon('3', "shared")}));
    assert_ne!(first, second);
}

#[test]
fn addon_saved_progress_receipt_and_merge_keep_the_original_identity() {
    let content = addon('2', "shared");
    let video = json!({"content":content,"id":"shared:1:2"});
    let saved = call(json!({
        "op":"apply_write", "target":content,
        "write":{"kind":"save","at":[1000,0,D]}, "now":1000
    }));
    assert_eq!(saved["documents"][0]["content"], content);
    assert_eq!(saved["documents"][0]["status"]["value"], "watchlist");

    let progressed = call(json!({
        "op":"apply_write", "target":video,
        "write":{"kind":"progress","value":0.5,"seconds":1200,"at":[2000,0,D]},
        "videos":[], "groups":[], "now":2000
    }));
    let progress = &progressed["documents"][0];
    assert_eq!(progress["video"], video);
    assert_eq!(progress["register"]["progress"]["value"], 0.5);

    let receipt = json!({
        "v":2,"identityVersion":1,"id":"99999999999999999999999999999999",
        "video":video,"positionSeconds":100,"durationSeconds":100,"completed":true,
        "endedAt":3000
    });
    let applied = call(json!({"op":"playback_receipt_apply_v1","receipt":receipt,"device":D}));
    assert_eq!(applied["document"]["video"], video);
    assert_eq!(applied["document"]["register"]["progress"]["value"], 1.0);
    assert_eq!(applied["document"]["register"]["plays"]["0"], 3000);

    let newer = progressed["documents"][0].clone();
    let merged = call(json!({"op":"doc_merge","a":progress,"b":newer}));
    assert_eq!(merged["video"], video);
}

#[test]
fn covering_resets_hide_offline_video_state() {
    let content = addon('2', "shared");
    let group = json!({"content":content,"id":"season:1"});
    let video = json!({"content":content,"id":"shared:1:2"});
    let title = json!({"format":6,"kind":"title","content":content,"videosReset":[5000,0,D]});
    let group_document =
        json!({"format":6,"kind":"video-group","group":group,"videosReset":[6000,0,D]});
    let video_document = json!({
        "format":6,"kind":"video","video":video,"group":group,
        "register":{"progress":{"value":1,"at":[5500,0,D],"viewing":2,"seconds":1200},
            "imported":false,"plays":{"2":5500},"cleared":null}
    });
    let state = call(json!({
        "op":"video_state_v1","title":title,"group":group_document,"video":video_document,"now":7000
    }));
    assert_eq!(state["watched"], false);
    assert!(state["resume"].is_null());
    assert_eq!(state["plays"], json!([]));
}

#[test]
fn reset_then_new_progress_advances_viewing_and_survives_offline_merge() {
    let content = addon('2', "shared");
    let group = json!({"content":content,"id":"season:1"});
    let video = json!({"content":content,"id":"shared:1:2"});
    let title = json!({"format":6,"kind":"title","content":content,"videosReset":[5000,0,D]});
    let group_document =
        json!({"format":6,"kind":"video-group","group":group,"videosReset":[6000,0,D]});
    let offline = json!({
        "format":6,"kind":"video","video":video,"group":group,
        "register":{"progress":{"value":0.8,"at":[5500,0,D],"viewing":2,"seconds":960},
            "imported":false,"plays":{},"cleared":null}
    });

    let written = call(json!({
        "op":"apply_write","target":video,"title":title,"groups":[group_document],
        "videos":[offline],"write":{"kind":"progress","value":0.2,"seconds":240,
            "at":[7000,0,D]},"now":7000
    }));
    let fresh = &written["documents"][0];
    assert_eq!(fresh["group"], group);
    assert_eq!(fresh["register"]["progress"]["viewing"], 3);

    let merged = call(json!({"op":"doc_merge","a":offline,"b":fresh}));
    assert_eq!(merged["register"]["progress"]["value"], 0.2);
    assert_eq!(merged["register"]["progress"]["viewing"], 3);
    let state = call(json!({
        "op":"video_state_v1","title":title,"group":group_document,"video":merged,"now":7000
    }));
    assert_eq!(state["resume"]["value"], 0.2);
}

#[test]
fn stale_progress_replay_cannot_replace_post_reset_progress() {
    let content = addon('2', "shared");
    let group = json!({"content":content,"id":"season:1"});
    let video = json!({"content":content,"id":"shared:1:2"});
    let title = json!({"format":6,"kind":"title","content":content,"videosReset":[5000,0,D]});
    let group_document =
        json!({"format":6,"kind":"video-group","group":group,"videosReset":[6000,0,D]});
    let current = json!({
        "format":6,"kind":"video","video":video,"group":group,
        "register":{"progress":{"value":0.2,"at":[7000,0,D],"viewing":3,"seconds":240},
            "imported":false,"plays":{},"cleared":null}
    });

    let replayed = call(json!({
        "op":"apply_write","target":video,"title":title,"groups":[group_document],
        "videos":[current],"write":{"kind":"progress","value":0.8,"seconds":960,
            "at":[5500,0,D]},"now":7000
    }));
    assert_eq!(replayed["documents"], json!([]));
}

#[test]
fn video_merge_uses_the_v1_identity_even_when_group_context_arrives_later() {
    let content = addon('2', "shared");
    let video = json!({"content":content,"id":"shared:1:2"});
    let group = json!({"content":content,"id":"season:1"});
    let ungrouped = json!({
        "format":6,"kind":"video","video":video,
        "register":{"progress":{"value":0.4,"at":[1000,0,D],"viewing":0},
            "imported":false,"plays":{},"cleared":null}
    });
    let grouped = json!({
        "format":6,"kind":"video","video":video,"group":group,
        "register":{"progress":{"value":0.5,"at":[2000,0,D],"viewing":0},
            "imported":false,"plays":{},"cleared":null}
    });
    let ab = call(json!({"op":"doc_merge","a":ungrouped,"b":grouped}));
    let ba = call(json!({"op":"doc_merge","a":grouped,"b":ungrouped}));
    assert_eq!(ab, ba);
    assert_eq!(ab["video"], video);
    assert_eq!(ab["group"], group);
    assert_eq!(ab["register"]["progress"]["value"], 0.5);
}

#[test]
fn deterministic_tmdb_migration_never_invents_an_addon_mapping() {
    let title = json!({
        "format":4,"kind":"title","title":{"type":"movie","id":550},
        "status":{"value":"watchlist","at":[1000,0,D]},
        "resume":{"value":0.4,"at":[2000,0,D],"viewing":1,"seconds":420},
        "watch":{"imported":false,"plays":{},"cleared":null}
    });
    let migrated = call(json!({"op":"identity_migrate_v1","documents":[title]}));
    assert_eq!(migrated["minimum"], 6);
    assert_eq!(migrated["documents"].as_array().unwrap().len(), 2);
    for document in migrated["documents"].as_array().unwrap() {
        let primary = document
            .get("content")
            .or_else(|| document.get("video").and_then(|video| video.get("content")))
            .unwrap();
        assert_eq!(
            primary,
            &json!({"namespace":"tmdb","type":"movie","id":"550"})
        );
    }
}

#[test]
fn tmdb_episode_resets_and_delivery_receipts_migrate_to_video_documents() {
    let season = json!({
        "format":4,"kind":"season","title":{"type":"tv","id":1399},"season":1,
        "seasonReset":[3000,0,D],
        "episodes":{"2":{"progress":{"value":0.5,"at":[2000,0,D],"viewing":2,"seconds":1200},
            "imported":false,"plays":{},"cleared":null}}
    });
    let delivery = json!({
        "format":4,"kind":"delivery","provider":"simkl","account":"4812736",
        "title":{"type":"tv","id":1399},"season":1,
        "entries":{"2":["w",2,2000,[2000,0,D],[3,1,D]]}
    });
    let migrated = call(json!({"op":"identity_migrate_v1","documents":[season,delivery]}));
    let documents = migrated["documents"].as_array().unwrap();
    assert!(documents.iter().any(|document| {
        document["kind"] == "video-group"
            && document["group"]["id"] == "season:1"
            && document["videosReset"] == json!([3000, 0, D])
    }));
    assert!(documents.iter().any(|document| {
        document["kind"] == "video"
            && document["video"]["id"] == "episode:1:2"
            && document["register"]["progress"]["viewing"] == 2
    }));
    assert!(documents.iter().any(|document| {
        document["kind"] == "delivery"
            && document["video"]["id"] == "episode:1:2"
            && document["entries"]["watch"][0] == "w"
    }));
}

#[test]
fn legacy_kid_approvals_migrate_to_content_keys_with_tombstones_and_extensions() {
    let migrated = call(json!({
        "op":"identity_migrate_approvals_v1",
        "document":{
            "format":4,"kind":"kid-title-approvals","schema":1,
            "kid":"11111111111111111111111111111111","extension":{"kept":true},
            "approvals":{
                "movie:550":{"value":"allow","at":[1000,0,D],"entryExtension":1},
                "tv:1399":{"value":"tombstone","at":[2000,0,D]}
            }
        }
    }));
    assert_eq!(migrated["format"], 6);
    assert_eq!(migrated["schema"], 2);
    assert_eq!(migrated["extension"], json!({"kept":true}));
    assert_eq!(
        migrated["approvals"]["c1:eyJpZCI6IjU1MCIsIm5hbWVzcGFjZSI6InRtZGIiLCJ0eXBlIjoibW92aWUifQ"]
            ["entryExtension"],
        1
    );
    assert_eq!(
        migrated["approvals"]["c1:eyJpZCI6IjEzOTkiLCJuYW1lc3BhY2UiOiJ0bWRiIiwidHlwZSI6InR2In0"]
            ["value"],
        "tombstone"
    );
}

#[test]
fn tracker_projection_and_minimum_cutover_are_explicit() {
    let addon = addon('1', "local-7");
    assert_eq!(
        call(json!({
            "op":"tracker_identity_v1","primary":addon,"external":[],"supported":["tmdb","imdb"]
        })),
        "skipped:unsupported_identity"
    );
    assert_eq!(
        call(json!({
            "op":"tracker_identity_v1","primary":addon,
            "external":[{"namespace":"imdb","type":"title","id":"tt0137523"}],
            "supported":["imdb"]
        })),
        "deliver:imdb:title:tt0137523"
    );
    assert_eq!(
        call(json!({"op":"identity_wire_gate_v1","client":5,"minimum":6})),
        json!({"status":426,"error":"upgrade_required","min":6})
    );
    assert_eq!(
        call(json!({"op":"identity_wire_gate_v1","client":5,"minimum":4})),
        json!({"status":200,"minimum":4})
    );
    let legacy_write: Value = serde_json::from_str(&evaluate(
        &json!({
            "op":"apply_write","minimum":6,"target":{"type":"movie","id":550},
            "write":{"kind":"title","at":[1000,0,D],"fields":{"status":"watchlist"}},
            "now":1000
        })
        .to_string(),
    ))
    .unwrap();
    assert_eq!(legacy_write["error"], "upgrade_required");
}

#[test]
fn den_spec_content_identity_vectors() {
    let Some(vector) = spec_vector("content-identity-v1.json") else {
        return;
    };
    for case in vector["contentCases"].as_array().unwrap() {
        assert_eq!(
            call(json!({"op":"identity_key_v1","kind":"content","identity":case["identity"]})),
            case["key"],
            "{}",
            case["name"]
        );
    }
    for (member, kind) in [("videoCases", "video"), ("groupCases", "group")] {
        for case in vector[member].as_array().unwrap() {
            assert_eq!(
                call(json!({"op":"identity_key_v1","kind":kind,"identity":case["identity"]})),
                case["key"],
                "{}",
                case["name"]
            );
        }
    }
    for case in vector["operationCases"].as_array().unwrap() {
        match case["operation"].as_str().unwrap() {
            "save" => {
                let answer = call(json!({
                    "op":"apply_write","target":case["content"],
                    "write":{"kind":"save","at":case["at"]},"now":1800000000000i64
                }));
                assert_eq!(answer["documents"][0], case["expected"], "{}", case["name"]);
            }
            "progress" => {
                let progress = &case["progress"];
                let answer = call(json!({
                    "op":"apply_write","target":case["video"],"groups":[],"videos":[],
                    "write":{"kind":"progress","value":progress["value"],"at":progress["at"],
                        "viewing":progress["viewing"],"seconds":progress["seconds"]},
                    "now":1800000000000i64
                }));
                assert_eq!(answer["documents"][0], case["expected"], "{}", case["name"]);
            }
            "receipt" => {
                let answer = call(json!({
                    "op":"playback_receipt_apply_v1","receipt":case["receipt"],"device":D
                }));
                assert_eq!(
                    answer["document"]["register"]["progress"], case["expectedProgress"],
                    "{}",
                    case["name"]
                );
            }
            operation => panic!("unknown vector operation {operation}"),
        }
    }
    for case in vector["trackerCases"].as_array().unwrap() {
        let primary = case
            .get("primary")
            .cloned()
            .unwrap_or_else(|| addon('1', "local-7"));
        assert_eq!(
            call(json!({
                "op":"tracker_identity_v1","primary":primary,
                "external":case.get("external").cloned().unwrap_or_else(|| json!([])),
                "supported":case["supported"]
            })),
            case["outcome"],
            "{}",
            case["name"]
        );
    }
    let receipts = spec_vector("playback-receipts-v2.json").expect("playback receipt vectors");
    let video_document = &receipts["identityApplication"]["expected"]["videoDocument"];
    assert_eq!(
        call(json!({"op":"doc_name","document":video_document})),
        receipts["identityApplication"]["expected"]["videoName"]
    );
    let encoded = call(json!({"op":"doc_encode","document":video_document,"write":true}));
    let decoded = call(json!({
        "op":"doc_decode","plaintext":encoded["plaintext"],"name":encoded["name"]
    }));
    assert_eq!(decoded["document"], *video_document);
    assert_eq!(
        call(json!({
            "op":"doc_name","document":receipts["videoDelivery"]["document"]
        })),
        receipts["videoDelivery"]["name"]
    );
    assert_eq!(vector["cutover"]["wireMinimum"], 6);
    assert_eq!(vector["cutover"]["dualWrite"], false);
    assert_eq!(
        call(json!({"op":"identity_wire_gate_v1","client":5,"minimum":6})),
        vector["cutover"]["oldClient"]
    );
}
