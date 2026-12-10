//! The subtitle a playback turns on by itself, and which track of its language: one rule for the Apple TV, the iPhone
//! and Den Web (den-edge#1480). Each client reads its own tracks into the request and applies the answer.
//!
//! Read from `Value`s rather than derived types, as `sources` is, so the web modules carry no visitor per field.

use crate::media::{canonical, filename_languages};
use serde_json::{json, Map, Value};

const INVALID: &str = "invalid_request";

fn flag(object: &Map<String, Value>, name: &str) -> Result<bool, String> {
    match object.get(name) {
        None | Some(Value::Null) => Ok(false),
        Some(value) => value.as_bool().ok_or_else(|| INVALID.into()),
    }
}

fn text<'a>(object: &'a Map<String, Value>, name: &str) -> Result<Option<&'a str>, String> {
    match object.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value.as_str().map(Some).ok_or_else(|| INVALID.into()),
    }
}

fn list<'a>(object: &'a Map<String, Value>, name: &str) -> Result<&'a [Value], String> {
    match object.get(name) {
        None | Some(Value::Null) => Ok(&[]),
        Some(value) => value
            .as_array()
            .map(Vec::as_slice)
            .ok_or_else(|| INVALID.into()),
    }
}

/// One of the file's own subtitle tracks (or any a client lists as its own): its tag and roles.
struct Embedded {
    /// Canonical; an untagged track carries the language `untagged_language` reads it as, else empty.
    language: String,
    /// The language is read from the release rather than tagged, so a tagged track of it ranks first.
    assumed: bool,
    forced: bool,
    hearing_impaired: bool,
    commentary: bool,
    bitmap: bool,
    default: bool,
}

/// One downloaded subtitle (OpenSubtitles through den-subtitles).
struct External {
    language: String,
    /// It covers only part of the dialogue: the downloaded equivalent of a forced track.
    partial: bool,
    hash_match: bool,
}

/// The language an untagged own track (no tag, `und` or `unknown`) is read as: English, unless the release's file
/// name names other languages and not English. Then it is the one it names, or stays untagged when it names several.
fn untagged_language(filename: Option<&str>) -> String {
    let named = filename.map(filename_languages).unwrap_or_default();
    match named.as_slice() {
        [] => "en".into(),
        _ if named.iter().any(|l| l == "en") => "en".into(),
        [only] => only.clone(),
        _ => String::new(),
    }
}

fn embedded(value: &Value, untagged: &str) -> Result<Embedded, String> {
    let track = value.as_object().ok_or(INVALID)?;
    let tagged = canonical(text(track, "language")?.unwrap_or("").trim());
    let assumed = matches!(tagged.as_str(), "" | "und" | "unknown");
    Ok(Embedded {
        language: if assumed {
            untagged.to_string()
        } else {
            tagged
        },
        assumed: assumed && !untagged.is_empty(),
        forced: flag(track, "forced")?,
        hearing_impaired: flag(track, "hearing_impaired")?,
        commentary: flag(track, "commentary")?,
        bitmap: flag(track, "bitmap")?,
        default: flag(track, "default")?,
    })
}

fn external(value: &Value) -> Result<External, String> {
    let track = value.as_object().ok_or(INVALID)?;
    Ok(External {
        language: canonical(text(track, "language")?.ok_or(INVALID)?),
        partial: flag(track, "partial")?,
        hash_match: flag(track, "hash_match")?,
    })
}

/// Audio in the subtitle's language on a title made in another: a dub, which a forced track completes and a full
/// one would only repeat.
fn dub(audio: Option<&str>, original: Option<&str>, subtitle: &str) -> bool {
    match (audio, original) {
        (Some(audio), Some(original)) => audio == subtitle && original != subtitle,
        _ => false,
    }
}

/// Full 0, hearing-impaired 1, forced 2; a dub turns full and forced around.
fn embedded_tier(track: &Embedded, dub: bool) -> i64 {
    let tier = if track.forced {
        2
    } else if track.hearing_impaired {
        1
    } else {
        0
    };
    if dub {
        2 - tier
    } else {
        tier
    }
}

fn embedded_rank(track: &Embedded, dub: bool) -> i64 {
    let mut score = -embedded_tier(track, dub) * 1_000;
    if track.commentary {
        score -= 10_000;
    }
    if track.bitmap {
        score -= 5;
    }
    if track.assumed {
        score -= 2;
    }
    if track.default {
        score += 1;
    }
    score
}

fn external_tier(track: &External, dub: bool) -> i64 {
    let tier = if track.partial { 2 } else { 0 };
    if dub {
        2 - tier
    } else {
        tier
    }
}

fn external_rank(track: &External, dub: bool) -> i64 {
    -external_tier(track, dub) * 1_000 + if track.hash_match { 100 } else { 0 }
}

/// The first of the best-ranked: a later track must rank strictly higher to win.
fn best(indices: impl Iterator<Item = usize>, rank: impl Fn(usize) -> i64) -> Option<usize> {
    indices.fold(None, |chosen, i| match chosen {
        Some(c) if rank(i) <= rank(c) => Some(c),
        _ => Some(i),
    })
}

/// The language to show, or none. An explicit choice stands as it is. Automatic: nothing without audio to judge by.
/// Audio already in the viewer's language gets nothing, unless it is a dub with a forced track in it. Otherwise
/// the viewer's language where there is a track in it, else English.
fn language(
    explicit: bool,
    asked: Option<&str>,
    viewer: &str,
    audio: Option<&str>,
    original: Option<&str>,
    usable: &[String],
    partial: &[String],
) -> Option<String> {
    if explicit {
        return asked.map(canonical);
    }
    let audio = audio?;
    if audio == viewer {
        return (original != Some(viewer) && partial.iter().any(|l| l == viewer))
            .then(|| viewer.to_string());
    }
    if usable.iter().any(|l| l == viewer) {
        return Some(viewer.to_string());
    }
    usable.iter().any(|l| l == "en").then(|| "en".to_string())
}

/// `subtitle_pick`: `{outcome: "pick", source: "embedded" | "external", index}` with an index into that list, or
/// `{outcome: "pending"}` (nothing yet; a later inventory may match) or `{outcome: "settled"}` (nothing will).
///
/// Request: `language` and `explicit` (the viewer's setting; `explicit` with no language is Off), `viewer` (their
/// languages, the first one decides; English without one), `audio` (the language heard; untagged is taken as the
/// title's `original`), `embedded` and `external` (the tracks), `settled` (the add-on lookup for this source has
/// finished) and `filename` (the release's file name). An own track without a language tag is English unless the
/// file name names another language (`untagged_language`); a tagged track of the same language ranks above it.
/// Among the tracks of the chosen language a forced or partial one is a candidate only in a dub, where it
/// ranks first; otherwise full, then hearing-impaired, a commentary last. The file's own track wins a tie with a
/// download: it needs no network and is already in sync.
pub fn pick(input: &Map<String, Value>) -> Result<Value, String> {
    let explicit = flag(input, "explicit")?;
    let asked = text(input, "language")?;
    let original = text(input, "original")?.map(canonical);
    let original = original.as_deref();
    let heard = text(input, "audio")?.map(|a| canonical(a.trim()));
    let audio = match heard.as_deref() {
        Some(a) if !a.is_empty() && a != "und" => Some(a),
        _ => original,
    };
    let mut viewer = "en".to_string();
    for language in list(input, "viewer")? {
        let language = canonical(language.as_str().ok_or(INVALID)?);
        if !language.is_empty() {
            viewer = language;
            break;
        }
    }
    let untagged = untagged_language(text(input, "filename")?);
    let embedded = list(input, "embedded")?
        .iter()
        .map(|track| embedded(track, &untagged))
        .collect::<Result<Vec<_>, _>>()?;
    let external = list(input, "external")?
        .iter()
        .map(external)
        .collect::<Result<Vec<_>, _>>()?;
    let settled = flag(input, "settled")?;

    let dub_in = |language: &str| dub(audio, original, language);
    let mut usable = Vec::new();
    let mut partial = Vec::new();
    for track in &embedded {
        if !track.language.is_empty() && (!track.forced || dub_in(&track.language)) {
            usable.push(track.language.clone());
        }
        if track.forced && !track.language.is_empty() {
            partial.push(track.language.clone());
        }
    }
    for track in &external {
        if !track.partial || dub_in(&track.language) {
            usable.push(track.language.clone());
        }
        if track.partial && !track.language.is_empty() {
            partial.push(track.language.clone());
        }
    }

    let chosen = language(explicit, asked, &viewer, audio, original, &usable, &partial);
    if let Some(language) = chosen {
        let dub = dub_in(&language);
        let own = best(
            (0..embedded.len())
                .filter(|&i| embedded[i].language == language && (dub || !embedded[i].forced)),
            |i| embedded_rank(&embedded[i], dub),
        );
        let downloaded = best(
            (0..external.len())
                .filter(|&i| external[i].language == language && (dub || !external[i].partial)),
            |i| external_rank(&external[i], dub),
        );
        if let Some(index) = own {
            let wins = downloaded.is_none_or(|d| {
                embedded_tier(&embedded[index], dub) <= external_tier(&external[d], dub)
            });
            if wins {
                return Ok(json!({"outcome": "pick", "source": "embedded", "index": index}));
            }
        }
        if let Some(index) = downloaded {
            return Ok(json!({"outcome": "pick", "source": "external", "index": index}));
        }
    }
    // Automatic mode never settles: the audio and the inventory can still change its answer. An explicit language
    // waits for the add-on lookup, which may hold it; Off is final at once.
    let done = explicit && (asked.is_none() || settled);
    Ok(json!({"outcome": if done { "settled" } else { "pending" }}))
}
