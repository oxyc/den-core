//! Library-v4 policy (den-spec `wire/library-v4.md`): documents, their encoding and merge, derived state, writes,
//! tracker delivery. Pure: every clock and provider fact is an input, and sealing and the
//! HMAC check stay with the clients (§14).

pub mod codec;
#[cfg(feature = "library-columns")]
pub mod columns;
pub mod delivery;
pub mod doc;
pub mod jcs;
pub mod merge;
pub mod state;
pub mod write;

use doc::{identity, sanitize, Identity, Kind, FORMAT};
use serde_json::{json, Map, Value};

/// A document checked as a reader checks one: a format-4 object of a known kind with a valid identity, its
/// malformed parts dropped. For ops whose input is a document the client already decoded.
pub fn checked(value: &Value) -> Result<(Identity, Map<String, Value>), String> {
    let mut doc = value.as_object().cloned().ok_or("invalid_document")?;
    let format = doc.get("format").and_then(Value::as_u64);
    let identity = identity(&doc)?;
    match format {
        Some(FORMAT) => {}
        Some(f) if f > FORMAT => return Err("newer_format".into()),
        _ => return Err("invalid_format".into()),
    }
    sanitize(&identity, &mut doc, &mut Vec::new());
    Ok((identity, doc))
}

/// A newer document read for the fields this spec defines (§4 *Newer rows*): its known parts checked as format 4's,
/// so a part the newer format reshaped is dropped rather than failing the read. A new entry shape comes with a newer
/// format (§9), so its delivery entries are kept as they are.
pub fn read_newer(
    identity: &Identity,
    doc: &Map<String, Value>,
    dropped: &mut Vec<Value>,
) -> Map<String, Value> {
    let mut doc = doc.clone();
    let entries = doc.remove("entries");
    sanitize(identity, &mut doc, dropped);
    if let Some(entries) = entries {
        doc.insert("entries".into(), entries);
    }
    doc
}

/// A document as state is read from it: like `checked`, but a newer `format` is read for the fields this spec
/// defines (§4 *Newer rows*).
pub fn readable(value: &Value) -> Result<Map<String, Value>, String> {
    into_readable(value.clone())
}

/// `readable` of a document the caller no longer needs, which becomes the result rather than being copied into it.
pub fn into_readable(value: Value) -> Result<Map<String, Value>, String> {
    let Value::Object(mut doc) = value else {
        return Err("invalid_document".into());
    };
    // `checked`'s order: the identity is checked before the format.
    let identity = identity(&doc)?;
    match doc.get("format").and_then(Value::as_u64) {
        Some(FORMAT) => sanitize(&identity, &mut doc, &mut Vec::new()),
        Some(f) if f > FORMAT => return Ok(read_newer(&identity, &doc, &mut Vec::new())),
        _ => return Err("invalid_format".into()),
    }
    Ok(doc)
}

/// `doc_merge` (§6, §9): two versions of one document.
pub fn doc_merge(a: &Value, b: &Value) -> Result<Value, String> {
    #[cfg(feature = "identity-v1-library")]
    if a.get("format").and_then(Value::as_u64) == Some(crate::identity_v1::FORMAT)
        || b.get("format").and_then(Value::as_u64) == Some(crate::identity_v1::FORMAT)
    {
        return crate::identity_v1::doc_merge(a, b);
    }
    let (ia, a) = checked(a)?;
    let (ib, b) = checked(b)?;
    if ia != ib {
        return Err("identity_mismatch".into());
    }
    Ok(merge::merge(&ia, &a, &b))
}

/// `doc_decode` (§4, §14): plaintext → a document with the parts it dropped, a JSON row, or unreadable / newer.
/// `expected` is the name the row's `k` was checked against, when the caller knows it.
pub fn decode(plaintext: &[u8], expected: Option<&str>) -> Value {
    let unreadable = |reason: &str| json!({"status": "unreadable", "reason": reason});
    let text = match plaintext.first() {
        None => return unreadable("empty"),
        Some(&codec::COMPRESSED) => match codec::inflate(&plaintext[1..]) {
            Ok(text) => text,
            Err(reason) => return unreadable(reason),
        },
        Some(b'{') => plaintext.to_vec(),
        // §15 pins a JSON plaintext with leading whitespace as unreadable, not as a newer framing.
        Some(b' ' | b'\t' | b'\n' | b'\r') => return unreadable("leading_whitespace"),
        Some(_) => return json!({"status": "newer", "reason": "framing"}),
    };
    // serde_json refuses invalid UTF-8 and a lone surrogate escape, which JCS cannot serialize.
    let value: Value = match serde_json::from_slice(&text) {
        Ok(value) => value,
        Err(_) => return unreadable("invalid_json"),
    };
    let Some(row) = value.as_object() else {
        return unreadable("not_object");
    };
    if codec::depth(&value) > codec::MAX_DEPTH {
        return unreadable("depth");
    }
    #[cfg(feature = "identity-v1-library")]
    if row.get("format").and_then(Value::as_u64) == Some(crate::identity_v1::FORMAT) {
        let (identity, document) = match crate::identity_v1::checked(&value) {
            Ok(checked) => checked,
            Err(_) => return unreadable("identity"),
        };
        let name = match identity.name() {
            Ok(name) => name,
            Err(_) => return unreadable("identity"),
        };
        if expected.is_some_and(|expected| expected != name) {
            return unreadable("identity");
        }
        return json!({"status": "document", "name": name, "document": document, "dropped": []});
    }
    let kind = row.get("kind").and_then(Value::as_str);
    if kind.and_then(Kind::parse).is_none() {
        let legacy = matches!(kind, Some("rec" | "wat" | "snt" | "ep"))
            || (kind == Some("set")
                && row["name"]
                    .as_str()
                    .is_some_and(|n| n.starts_with("tracker-event:")));
        return json!({
            "status": "row",
            "name": crate::wire::name(&value).ok(),
            "legacy": legacy,
            "row": value,
        });
    }
    let format = match row.get("format").and_then(Value::as_u64) {
        Some(format) if format >= FORMAT => format,
        _ => return unreadable("format"),
    };
    let identity = match identity(row) {
        Ok(identity) => identity,
        Err(_) => return unreadable("identity"),
    };
    let name = identity.name();
    if expected.is_some_and(|expected| expected != name) {
        return unreadable("identity");
    }
    let mut dropped = Vec::new();
    if format == FORMAT {
        let mut doc = row.clone();
        sanitize(&identity, &mut doc, &mut dropped);
        return json!({"status": "document", "name": name, "document": doc, "dropped": dropped});
    }
    let doc = read_newer(&identity, row, &mut dropped);
    json!({"status": "newer", "reason": "format", "name": name, "document": doc, "dropped": dropped})
}

/// `doc_encode` (§4, §14): document → plaintext, or `too_large` against the cap. A writer decodes what it
/// encoded and refuses a value that does not decode to the same document (§4 *Writers check themselves*).
pub fn encode(document: &Value, write: bool) -> Result<Value, String> {
    Ok(match encoded(document, write)? {
        Encoded::Plaintext {
            name,
            plaintext,
            sealed,
        } => json!({"name": name, "plaintext": codec::base64(&plaintext), "sealed": sealed}),
        Encoded::TooLarge(too_large) => too_large,
    })
}

/// `doc_encode`'s answer before it is written as JSON.
pub enum Encoded {
    Plaintext {
        name: String,
        plaintext: Vec<u8>,
        sealed: usize,
    },
    /// `doc_encode`'s `too_large` answer.
    TooLarge(Value),
}

/// `encode`, the plaintext as bytes.
pub fn encoded(document: &Value, write: bool) -> Result<Encoded, String> {
    #[cfg(feature = "identity-v1-library")]
    let name = if document.get("format").and_then(Value::as_u64) == Some(crate::identity_v1::FORMAT)
    {
        let (identity, _) = crate::identity_v1::checked(document)?;
        identity.name()?
    } else {
        let (identity, _) = checked(document)?;
        identity.name()
    };
    #[cfg(not(feature = "identity-v1-library"))]
    let name = checked(document)?.0.name();
    let cap = if write {
        codec::WRITE_CAP
    } else {
        codec::ROW_CAP
    };
    let size = jcs::jcs(document).len();
    if size > codec::MAX_JCS {
        return Ok(Encoded::TooLarge(
            json!({"too_large": true, "reason": "jcs", "jcs": size, "cap": cap}),
        ));
    }
    let plaintext = codec::compress(document)?;
    let sealed = codec::sealed_len(plaintext.len());
    if sealed > cap {
        return Ok(Encoded::TooLarge(
            json!({"too_large": true, "reason": "sealed", "sealed": sealed, "cap": cap}),
        ));
    }
    let back = decode(&plaintext, Some(&name));
    if back["status"] != "document" || !jcs::same(&back["document"], document) {
        return Err(format!("self_check:{name}"));
    }
    Ok(Encoded::Plaintext {
        name,
        plaintext,
        sealed,
    })
}

/// The most unreadable rows one compaction removes, and the greatest share of the rows read through its base they may
/// be, past a single row, which is removed whatever the library's size (§4 *Unreadable rows*). Corruption touches a
/// row or two; many at once is a wrong key or a decoder that disagrees
/// with the writer, and removing them would delete good rows for every device.
const COMPACTION_MAX_ROWS: u64 = 10;
const COMPACTION_MAX_PERCENT: u64 = 10;

/// `compaction_guard` (§4): whether a compaction may remove `unreadable` of the `rows` read through its base. When
/// it may not, the rows stay, delivery stays paused, and the client says so.
pub fn compaction_guard(unreadable: u64, rows: u64) -> Value {
    let reason = if unreadable == 0 {
        Some("nothing_unreadable")
    } else if unreadable > COMPACTION_MAX_ROWS {
        Some("too_many_rows")
    } else if unreadable > 1 && unreadable * 100 > rows.max(unreadable) * COMPACTION_MAX_PERCENT {
        Some("too_large_a_share")
    } else {
        None
    };
    match reason {
        None => json!({"compact": true}),
        Some(reason) => json!({"compact": false, "reason": reason}),
    }
}

/// `doc_name` (§3): the name a document's identity spells.
pub fn name(document: &Value) -> Result<String, String> {
    #[cfg(feature = "identity-v1-library")]
    if document.get("format").and_then(Value::as_u64) == Some(crate::identity_v1::FORMAT) {
        return crate::identity_v1::name(document);
    }
    Ok(identity(document.as_object().ok_or("invalid_document")?)?.name())
}

#[cfg(test)]
mod tests;
