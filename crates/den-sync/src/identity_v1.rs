//! Namespaced content and video identity (den-spec content-identity-v1).
//!
//! Format 6 deliberately reuses library-v4's framing, register, merge and size rules, while replacing numeric
//! TMDB coordinates with opaque namespaced identities.  This module is pure: cutover persistence and library
//! rewrites remain caller-owned, and the functions here produce the deterministic records to commit atomically.

use crate::library_v4::{self, doc, jcs, merge};
use crate::series::watched;
use crate::watch;
use crate::wire::{stamp, Stamp};
use serde_json::{json, Map, Value};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

pub const FORMAT: u64 = 6;
pub const IDENTITY_VERSION: u64 = 1;
pub const WIRE_MINIMUM: u64 = 6;

const DAY: i64 = 86_400_000;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContentIdentity {
    pub namespace: String,
    pub media_type: String,
    pub id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VideoIdentity {
    pub content: ContentIdentity,
    pub id: String,
}

pub type GroupIdentity = VideoIdentity;

fn bounded(value: &str, max: usize) -> bool {
    !value.is_empty() && value.len() <= max
}

fn lower_hex_32(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl ContentIdentity {
    fn value(&self) -> Value {
        json!({"namespace": self.namespace, "type": self.media_type, "id": self.id})
    }

    pub fn validate(&self) -> Result<(), String> {
        if !bounded(&self.namespace, 64)
            || !bounded(&self.media_type, 64)
            || !bounded(&self.id, 512)
        {
            return Err("invalid_content_identity".into());
        }
        if self.namespace == "tmdb" {
            let id = self
                .id
                .parse::<u64>()
                .ok()
                .filter(|id| *id > 0 && id.to_string() == self.id)
                .ok_or("invalid_content_identity")?;
            if id > crate::wire::MAX_SAFE_INTEGER
                || !matches!(self.media_type.as_str(), "movie" | "tv")
            {
                return Err("invalid_content_identity".into());
            }
        } else if let Some(authority) = self.namespace.strip_prefix("addon:") {
            if !lower_hex_32(authority) {
                return Err("invalid_content_identity".into());
            }
        }
        Ok(())
    }

    pub fn key(&self) -> Result<String, String> {
        self.validate()?;
        Ok(format!(
            "c1:{}",
            library_v4::codec::base64(&jcs::jcs(&self.value()))
        ))
    }
}

impl VideoIdentity {
    fn value(&self) -> Value {
        json!({"content": self.content.value(), "id": self.id})
    }

    pub fn validate(&self) -> Result<(), String> {
        self.content.validate()?;
        if !bounded(&self.id, 512) {
            return Err("invalid_video_identity".into());
        }
        Ok(())
    }

    pub fn key(&self, prefix: &str) -> Result<String, String> {
        self.validate()?;
        Ok(format!(
            "{prefix}:{}",
            library_v4::codec::base64(&jcs::jcs(&self.value()))
        ))
    }
}

pub fn content(value: &Value) -> Result<ContentIdentity, String> {
    let object = value.as_object().ok_or("invalid_content_identity")?;
    if object.len() != 3 {
        return Err("invalid_content_identity".into());
    }
    let identity = ContentIdentity {
        namespace: object
            .get("namespace")
            .unwrap_or(&Value::Null)
            .as_str()
            .ok_or("invalid_content_identity")?
            .into(),
        media_type: object
            .get("type")
            .unwrap_or(&Value::Null)
            .as_str()
            .ok_or("invalid_content_identity")?
            .into(),
        id: object
            .get("id")
            .unwrap_or(&Value::Null)
            .as_str()
            .ok_or("invalid_content_identity")?
            .into(),
    };
    identity.validate()?;
    Ok(identity)
}

pub fn video(value: &Value) -> Result<VideoIdentity, String> {
    let object = value.as_object().ok_or("invalid_video_identity")?;
    if object.len() != 2 {
        return Err("invalid_video_identity".into());
    }
    let identity = VideoIdentity {
        content: content(object.get("content").unwrap_or(&Value::Null))
            .map_err(|_| "invalid_video_identity")?,
        id: object
            .get("id")
            .unwrap_or(&Value::Null)
            .as_str()
            .ok_or("invalid_video_identity")?
            .into(),
    };
    identity.validate()?;
    Ok(identity)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Title,
    Group,
    Video,
    Delivery,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Identity {
    pub kind: Kind,
    pub content: ContentIdentity,
    pub video: Option<VideoIdentity>,
    pub group: Option<GroupIdentity>,
    pub provider: Option<String>,
    pub account: Option<String>,
}

impl Identity {
    pub fn name(&self) -> Result<String, String> {
        Ok(match self.kind {
            Kind::Title => format!("title:{}", self.content.key()?),
            Kind::Group => format!(
                "group:{}",
                self.group.as_ref().ok_or("identity")?.key("g1")?
            ),
            Kind::Video => format!(
                "video:{}",
                self.video.as_ref().ok_or("identity")?.key("v1")?
            ),
            Kind::Delivery => {
                let target = match &self.video {
                    Some(video) => video.key("v1")?,
                    None => self.content.key()?,
                };
                format!(
                    "dlv:{}:{}:{target}",
                    self.provider.as_deref().ok_or("identity")?,
                    self.account.as_deref().ok_or("identity")?
                )
            }
        })
    }

    fn members(&self) -> Map<String, Value> {
        let mut out = Map::from_iter([
            ("format".into(), json!(FORMAT)),
            (
                "kind".into(),
                json!(match self.kind {
                    Kind::Title => "title",
                    Kind::Group => "video-group",
                    Kind::Video => "video",
                    Kind::Delivery => "delivery",
                }),
            ),
        ]);
        match self.kind {
            Kind::Title => {
                out.insert("content".into(), self.content.value());
            }
            Kind::Group => {
                out.insert(
                    "group".into(),
                    self.group
                        .as_ref()
                        .map(VideoIdentity::value)
                        .unwrap_or(Value::Null),
                );
            }
            Kind::Video => {
                out.insert(
                    "video".into(),
                    self.video
                        .as_ref()
                        .map(VideoIdentity::value)
                        .unwrap_or(Value::Null),
                );
                if let Some(group) = &self.group {
                    out.insert("group".into(), group.value());
                }
            }
            Kind::Delivery => {
                out.insert("provider".into(), json!(self.provider));
                out.insert("account".into(), json!(self.account));
                out.insert("content".into(), self.content.value());
                if let Some(video) = &self.video {
                    out.insert("video".into(), video.value());
                }
            }
        }
        out
    }
}

pub fn identity(document: &Map<String, Value>) -> Result<Identity, String> {
    if document.get("format").and_then(Value::as_u64) != Some(FORMAT) {
        return Err("invalid_format".into());
    }
    let kind = match document.get("kind").and_then(Value::as_str) {
        Some("title") => Kind::Title,
        Some("video-group") => Kind::Group,
        Some("video") => Kind::Video,
        Some("delivery") => Kind::Delivery,
        _ => return Err("unknown_kind".into()),
    };
    let (primary, group) = match kind {
        Kind::Title => (content(document.get("content").ok_or("identity")?)?, None),
        Kind::Group => {
            let group = video(document.get("group").ok_or("identity")?)?;
            (group.content.clone(), Some(group))
        }
        Kind::Video => {
            let video_id = video(document.get("video").ok_or("identity")?)?;
            let group = document.get("group").map(video).transpose()?;
            if group
                .as_ref()
                .is_some_and(|group| group.content != video_id.content)
            {
                return Err("identity".into());
            }
            (video_id.content, group)
        }
        Kind::Delivery => (content(document.get("content").ok_or("identity")?)?, None),
    };
    let video_id = match kind {
        Kind::Video => Some(video(document.get("video").ok_or("identity")?)?),
        Kind::Delivery => document.get("video").map(video).transpose()?,
        _ => None,
    };
    if video_id
        .as_ref()
        .is_some_and(|video| video.content != primary)
    {
        return Err("identity".into());
    }
    let (provider, account) = if kind == Kind::Delivery {
        let provider = document
            .get("provider")
            .and_then(Value::as_str)
            .filter(|value| doc::valid_provider(value))
            .ok_or("identity")?;
        let account = document
            .get("account")
            .and_then(Value::as_str)
            .filter(|value| doc::valid_account(value))
            .ok_or("identity")?;
        (Some(provider.to_owned()), Some(account.to_owned()))
    } else {
        (None, None)
    };
    Ok(Identity {
        kind,
        content: primary,
        video: video_id,
        group,
        provider,
        account,
    })
}

fn reset_ok(value: &Value) -> bool {
    value.is_null() || stamp(value).is_ok()
}

fn stamped(value: &Value) -> bool {
    value
        .as_object()
        .is_some_and(|value| value.contains_key("value") && stamp(&value["at"]).is_ok())
}

fn known(identity: &Identity, member: &str) -> bool {
    if matches!(member, "format" | "kind") {
        return true;
    }
    match identity.kind {
        Kind::Title => matches!(
            member,
            "content"
                | "status"
                | "reaction"
                | "deleted"
                | "dismissed"
                | "addedAt"
                | "watchedAt"
                | "videosReset"
        ),
        Kind::Group => matches!(member, "group" | "videosReset"),
        Kind::Video => matches!(member, "video" | "group" | "register"),
        Kind::Delivery => matches!(
            member,
            "provider" | "account" | "content" | "video" | "entries"
        ),
    }
}

pub fn checked(value: &Value) -> Result<(Identity, Map<String, Value>), String> {
    let mut document = value.as_object().cloned().ok_or("invalid_document")?;
    let identity = identity(&document)?;
    let fields: Vec<String> = document.keys().cloned().collect();
    for field in fields {
        if !known(&identity, &field) {
            continue;
        }
        let valid = match (identity.kind, field.as_str()) {
            (_, "format" | "kind" | "content" | "video" | "group" | "provider" | "account") => true,
            (Kind::Title, "status" | "reaction" | "deleted" | "dismissed") => {
                stamped(&document[&field])
            }
            (Kind::Title, "addedAt") => doc::safe_i64(&document[&field]).is_some(),
            (Kind::Title, "watchedAt") => {
                document[&field].is_null() || doc::safe_i64(&document[&field]).is_some()
            }
            (Kind::Title | Kind::Group, "videosReset") => reset_ok(&document[&field]),
            (Kind::Video, "register") => document[&field].is_object(),
            (Kind::Delivery, "entries") => document[&field].is_object(),
            _ => true,
        };
        if !valid {
            document.remove(&field);
        }
    }
    if let Some(Value::Object(register)) = document.get_mut("register") {
        doc::sanitize_register(register, "register", &mut Vec::new());
    }
    if let Some(Value::Object(entries)) = document.get_mut("entries") {
        entries.retain(|key, value| {
            let valid_key = if identity.video.is_some() {
                key == "watch"
            } else {
                matches!(key.as_str(), "list" | "rating")
            };
            valid_key && doc::entry_ok(key, value)
        });
    }
    Ok((identity, document))
}

fn later_reset(a: &Value, b: &Value) -> Value {
    let key = |value: &Value| (!value.is_null(), stamp(value).unwrap_or_default());
    if key(a).cmp(&key(b)).then_with(|| jcs::cmp(a, b)) == Ordering::Less {
        b.clone()
    } else {
        a.clone()
    }
}

fn both(
    out: &mut Map<String, Value>,
    a: &Map<String, Value>,
    b: &Map<String, Value>,
    field: &str,
    rule: impl Fn(&Value, &Value) -> Value,
) {
    let value = match (a.get(field), b.get(field)) {
        (Some(a), Some(b)) => rule(a, b),
        (Some(value), None) | (None, Some(value)) => value.clone(),
        (None, None) => return,
    };
    out.insert(field.into(), value);
}

fn monotone(identity: &Identity, document: &Map<String, Value>) -> Stamp {
    let fields: &[&str] = match identity.kind {
        Kind::Title => &["status", "reaction", "deleted", "dismissed", "videosReset"],
        Kind::Group => &["videosReset"],
        _ => &[],
    };
    fields
        .iter()
        .filter_map(|field| {
            let value = document.get(*field)?;
            stamp(if value.is_object() {
                &value["at"]
            } else {
                value
            })
            .ok()
        })
        .max()
        .unwrap_or_default()
}

fn unknowns(identity: &Identity, document: &Map<String, Value>) -> Value {
    Value::Object(
        document
            .iter()
            .filter(|(key, _)| !known(identity, key))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    )
}

fn unknown_rank(value: &Value) -> (bool, Vec<u8>) {
    (
        value.as_object().is_some_and(|value| !value.is_empty()),
        jcs::jcs(value),
    )
}

pub fn doc_merge(a: &Value, b: &Value) -> Result<Value, String> {
    let (mut identity, a) = checked(a)?;
    let (other, b) = checked(b)?;
    if identity.name()? != other.name()? {
        return Err("identity_mismatch".into());
    }
    let (ua, ub) = (unknowns(&identity, &a), unknowns(&other, &b));
    let winner = monotone(&identity, &a)
        .cmp(&monotone(&identity, &b))
        .then_with(|| unknown_rank(&ua).cmp(&unknown_rank(&ub)));
    let unknown = if winner == Ordering::Less {
        identity = other;
        ub
    } else {
        ua
    };
    // A video's optional group is covering context, not part of its `v1:` identity.
    if identity.kind == Kind::Video {
        identity.group = None;
    }
    let mut out = identity.members();
    out.extend(unknown.as_object().cloned().unwrap_or_default());
    match identity.kind {
        Kind::Title => {
            for field in ["status", "reaction", "deleted", "dismissed"] {
                both(&mut out, &a, &b, field, merge::later);
            }
            both(&mut out, &a, &b, "videosReset", later_reset);
            both(&mut out, &a, &b, "addedAt", |a, b| {
                if a.as_i64() <= b.as_i64() { a } else { b }.clone()
            });
            both(&mut out, &a, &b, "watchedAt", |a, b| {
                match (a.as_i64(), b.as_i64()) {
                    (Some(a), Some(b)) => json!(a.min(b)),
                    (Some(_), None) => a.clone(),
                    _ => b.clone(),
                }
            });
        }
        Kind::Group => both(&mut out, &a, &b, "videosReset", later_reset),
        Kind::Video => {
            both(&mut out, &a, &b, "group", |a, b| {
                if jcs::cmp(a, b) == Ordering::Less {
                    b.clone()
                } else {
                    a.clone()
                }
            });
            both(&mut out, &a, &b, "register", merge::register);
        }
        Kind::Delivery => {
            let mut entries = Map::new();
            let empty = Map::new();
            let ae = a
                .get("entries")
                .and_then(Value::as_object)
                .unwrap_or(&empty);
            let be = b
                .get("entries")
                .and_then(Value::as_object)
                .unwrap_or(&empty);
            for key in ae.keys().chain(be.keys()) {
                let value = match (ae.get(key), be.get(key)) {
                    (Some(a), Some(b)) => merge::delivery_entry(a, b),
                    (Some(value), None) | (None, Some(value)) => value.clone(),
                    _ => continue,
                };
                entries.insert(key.clone(), value);
            }
            if !entries.is_empty() {
                out.insert("entries".into(), Value::Object(entries));
            }
        }
    }
    Ok(Value::Object(out))
}

fn default_register() -> Map<String, Value> {
    Map::from_iter([
        ("imported".into(), json!(false)),
        ("plays".into(), json!({})),
        ("cleared".into(), Value::Null),
    ])
}

fn effective_t(at: &Stamp, now: i64) -> i64 {
    if at.0 > now.saturating_add(DAY) {
        0
    } else {
        at.0
    }
}

fn reset_floor(resets: &[Stamp], now: i64) -> i64 {
    resets
        .iter()
        .map(|reset| effective_t(reset, now))
        .max()
        .unwrap_or(0)
}

fn at_of(value: Option<&Value>) -> Option<Stamp> {
    stamp(&value?["at"]).ok()
}

fn cleared_of(register: &Map<String, Value>) -> Option<(u64, Stamp)> {
    let cleared = register.get("cleared").filter(|value| !value.is_null())?;
    Some((doc::safe_u64(&cleared[0])?, stamp(&cleared[1]).ok()?))
}

fn register_stamps(register: &Map<String, Value>) -> [Option<Stamp>; 2] {
    [
        at_of(register.get("progress")),
        cleared_of(register).map(|(_, at)| at),
    ]
}

fn stale(stored: &[Option<Stamp>], at: &Stamp, now: i64) -> bool {
    stored
        .iter()
        .flatten()
        .any(|stored| effective_t(stored, now) > 0 && stored >= at)
}

fn plays_of(register: &Map<String, Value>) -> Vec<(i64, u64)> {
    register
        .get("plays")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(key, value)| Some((doc::play_key(key)?, doc::safe_u64(value)?)))
        .collect()
}

fn add_play(register: &mut Map<String, Value>, viewing: u64, at: u64) {
    let mut plays = plays_of(register);
    if plays.iter().any(|(key, _)| *key == viewing as i64) {
        return;
    }
    plays.push((viewing as i64, at));
    register.insert("plays".into(), Value::Object(merge::select(&mut plays)));
}

fn hidden_play(register: &Map<String, Value>, viewing: u64, reset: i64) -> bool {
    let cleared = cleared_of(register)
        .map(|(viewing, _)| viewing as i64)
        .unwrap_or(-1);
    plays_of(register)
        .iter()
        .any(|(key, at)| *key == viewing as i64 && (*at as i64 <= reset || *key <= cleared))
}

fn writer_stamp(value: &Value) -> Result<Stamp, String> {
    let at = stamp(value)?;
    let valid_device = at.2.is_empty()
        || at.2 == "local"
        || (at.2.len() == 16
            && at
                .2
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
    if at.0 == 0 || !valid_device {
        return Err("invalid_stamp".into());
    }
    Ok(at)
}

fn resets(title: Option<&Map<String, Value>>, group: Option<&Map<String, Value>>) -> Vec<Stamp> {
    [
        title.and_then(|document| document.get("videosReset")),
        group.and_then(|document| document.get("videosReset")),
    ]
    .into_iter()
    .flatten()
    .filter_map(|value| stamp(value).ok())
    .collect()
}

fn progress_value(write: &Value, at: &Stamp, viewing: u64) -> Result<Value, String> {
    let value = write["value"].as_f64().ok_or("invalid_progress")?;
    if !(0.0..=1.0).contains(&value) {
        return Err("invalid_progress".into());
    }
    let mut progress = json!({"value": write["value"], "at": at, "viewing": viewing});
    if let Some(seconds) = write.get("seconds").filter(|seconds| !seconds.is_null()) {
        if !seconds
            .as_f64()
            .is_some_and(|seconds| (0.0..=1e7).contains(&seconds))
        {
            return Err("invalid_seconds".into());
        }
        progress["seconds"] = seconds.clone();
    }
    if let Some(playing) = write.get("playing") {
        if !playing.is_boolean() {
            return Err("invalid_playing".into());
        }
        progress["playing"] = playing.clone();
    }
    Ok(progress)
}

fn episode_progress(
    register: &mut Map<String, Value>,
    write: &Value,
    at: &Stamp,
    resets: &[Stamp],
    now: i64,
) -> Result<(), String> {
    let reset = reset_floor(resets, now);
    let stored = register.get("progress").cloned();
    let viewing = stored
        .as_ref()
        .and_then(|progress| doc::safe_u64(&progress["viewing"]))
        .or_else(|| write.get("viewing").and_then(doc::safe_u64))
        .unwrap_or(0);
    let state = watch::episode_state(&Value::Object(register.clone()), resets, now)?;
    let value = write["value"].as_f64().ok_or("invalid_progress")?;
    let finished = !watched(value)
        && stored
            .as_ref()
            .is_some_and(|progress| watched(progress["value"].as_f64().unwrap_or(0.0)));
    let hidden = stored.as_ref().is_some_and(|progress| {
        stamp(&progress["at"]).is_ok_and(|stamp| effective_t(&stamp, now) <= reset)
    });
    let imported = stored.is_none()
        && register.get("imported").and_then(Value::as_bool) == Some(true)
        && state["watched"] == json!(true);
    let next = if finished || hidden || imported || hidden_play(register, viewing, reset) {
        viewing.checked_add(1).ok_or("viewing_overflow")?
    } else {
        viewing
    };
    if (stored.is_none() || next != viewing) && value <= 0.0 {
        return Ok(());
    }
    register.insert("progress".into(), progress_value(write, at, next)?);
    if watched(value) {
        add_play(register, next, at.0 as u64);
    }
    Ok(())
}

fn episode_mark_watched(
    register: &mut Map<String, Value>,
    write: &Value,
    at: &Stamp,
    resets: &[Stamp],
    now: i64,
) -> Result<(), String> {
    let state = watch::episode_state(&Value::Object(register.clone()), resets, now)?;
    if state["watched"] == json!(true) {
        return Ok(());
    }
    let reset = reset_floor(resets, now);
    let viewing = state["viewing"].as_u64().unwrap_or(0);
    let finished_hidden = register.get("progress").is_some_and(|progress| {
        watched(progress["value"].as_f64().unwrap_or(0.0))
            && stamp(&progress["at"]).is_ok_and(|stamp| effective_t(&stamp, now) <= reset)
    });
    let next = if finished_hidden || hidden_play(register, viewing, reset) {
        viewing + 1
    } else {
        viewing
    };
    register.insert(
        "progress".into(),
        json!({"value": 1, "at": at, "viewing": next}),
    );
    let watched_at = write
        .get("watched_at")
        .and_then(doc::safe_u64)
        .unwrap_or(at.0 as u64);
    add_play(register, next, watched_at);
    Ok(())
}

fn episode_unwatch(
    register: &mut Map<String, Value>,
    at: &Stamp,
    resets: &[Stamp],
    now: i64,
) -> Result<(), String> {
    let state = watch::episode_state(&Value::Object(register.clone()), resets, now)?;
    if state["watched"] != json!(true) && state["resume"].is_null() {
        return Ok(());
    }
    let viewing = state["viewing"].as_u64().unwrap_or(0);
    register.insert("cleared".into(), json!([viewing, at]));
    register.insert(
        "progress".into(),
        json!({"value": 0, "at": at, "viewing": viewing + 1}),
    );
    Ok(())
}

fn read_matching(
    documents: &[Value],
    wanted: &Identity,
) -> Result<Option<Map<String, Value>>, String> {
    let wanted_name = wanted.name()?;
    for document in documents {
        let (identity, document) = checked(document)?;
        if identity.name()? == wanted_name {
            return Ok(Some(document));
        }
    }
    Ok(None)
}

/// Format-6 write operation. `target` is a content or video identity; video writes may alternatively carry
/// `write.video`.  The caller supplies only the stored documents the operation can touch.
pub fn apply_write(
    write: &Value,
    target: &Value,
    title: Option<&Value>,
    groups: &[Value],
    videos: &[Value],
    now: i64,
) -> Result<Value, String> {
    let target_video = video(target).ok();
    let content_id = match &target_video {
        Some(video) => video.content.clone(),
        None => content(target)?,
    };
    let title_identity = Identity {
        kind: Kind::Title,
        content: content_id.clone(),
        video: None,
        group: None,
        provider: None,
        account: None,
    };
    let stored_title = title.map(checked).transpose()?;
    if stored_title
        .as_ref()
        .is_some_and(|(identity, _)| identity != &title_identity)
    {
        return Err("identity_mismatch".into());
    }
    let mut title_document = stored_title
        .as_ref()
        .map(|(_, document)| document.clone())
        .unwrap_or_else(|| title_identity.members());
    let kind = write
        .get("kind")
        .and_then(Value::as_str)
        .ok_or("invalid_write")?;
    let mut changed = Vec::new();
    match kind {
        "title" | "save" => {
            let at = writer_stamp(write.get("at").ok_or("invalid_write")?)?;
            let fields = if kind == "save" {
                Map::from_iter([("status".into(), json!("watchlist"))])
            } else {
                write
                    .get("fields")
                    .and_then(Value::as_object)
                    .cloned()
                    .ok_or("invalid_fields")?
            };
            for (field, value) in fields {
                if !matches!(
                    field.as_str(),
                    "status" | "reaction" | "deleted" | "dismissed"
                ) {
                    return Err(format!("invalid_field:{field}"));
                }
                let written = json!({"value": value, "at": at});
                let value = title_document
                    .get(&field)
                    .map(|stored| merge::later(stored, &written))
                    .unwrap_or(written);
                title_document.insert(field, value);
            }
            changed.push(Value::Object(title_document));
        }
        "content_reset" | "series_reset" => {
            let at = writer_stamp(write.get("at").ok_or("invalid_write")?)?;
            let written = json!(at);
            let value = title_document
                .get("videosReset")
                .map(|stored| later_reset(stored, &written))
                .unwrap_or(written);
            title_document.insert("videosReset".into(), value);
            changed.push(Value::Object(title_document));
        }
        "group_reset" | "season_reset" => {
            let at = writer_stamp(write.get("at").ok_or("invalid_write")?)?;
            let group = match write.get("group") {
                Some(group) => video(group)?,
                None if content_id.namespace == "tmdb" && content_id.media_type == "tv" => {
                    let season = doc::safe_u64(&write["season"]).ok_or("invalid_group")?;
                    VideoIdentity {
                        content: content_id.clone(),
                        id: format!("season:{season}"),
                    }
                }
                None => return Err("invalid_group".into()),
            };
            if group.content != content_id {
                return Err("identity_mismatch".into());
            }
            let identity = Identity {
                kind: Kind::Group,
                content: content_id,
                video: None,
                group: Some(group),
                provider: None,
                account: None,
            };
            let mut document =
                read_matching(groups, &identity)?.unwrap_or_else(|| identity.members());
            let written = json!(at);
            let value = document
                .get("videosReset")
                .map(|stored| later_reset(stored, &written))
                .unwrap_or(written);
            document.insert("videosReset".into(), value);
            changed.push(Value::Object(document));
        }
        "progress" | "receipt" | "mark_watched" | "unwatch" => {
            let video_id = target_video
                .or_else(|| write.get("video").and_then(|value| video(value).ok()))
                .ok_or("invalid_video_identity")?;
            if video_id.content != content_id {
                return Err("identity_mismatch".into());
            }
            let written_group = write.get("group").map(video).transpose()?;
            if written_group
                .as_ref()
                .is_some_and(|group| group.content != content_id)
            {
                return Err("identity_mismatch".into());
            }
            let identity = Identity {
                kind: Kind::Video,
                content: content_id.clone(),
                video: Some(video_id),
                group: written_group.clone(),
                provider: None,
                account: None,
            };
            let stored_video = read_matching(videos, &identity)?;
            let mut document = stored_video.clone().unwrap_or_else(|| identity.members());
            let stored_group = document.get("group").map(video).transpose()?;
            if written_group
                .as_ref()
                .zip(stored_group.as_ref())
                .is_some_and(|(written, stored)| written != stored)
            {
                return Err("identity_mismatch".into());
            }
            if let Some(group) = &written_group {
                document.insert("group".into(), group.value());
            }
            let group = written_group.or(stored_group);
            let mut register = document
                .get("register")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_else(default_register);
            let group_document = match &group {
                Some(group) => read_matching(
                    groups,
                    &Identity {
                        kind: Kind::Group,
                        content: content_id.clone(),
                        video: None,
                        group: Some(group.clone()),
                        provider: None,
                        account: None,
                    },
                )?,
                None => None,
            };
            let at = writer_stamp(write.get("at").ok_or("invalid_write")?)?;
            let covering = resets(
                stored_title.as_ref().map(|(_, document)| document),
                group_document.as_ref(),
            );
            if !stale(&register_stamps(&register), &at, now) {
                match kind {
                    "progress" => episode_progress(&mut register, write, &at, &covering, now)?,
                    "receipt" | "mark_watched" => {
                        episode_mark_watched(&mut register, write, &at, &covering, now)?
                    }
                    "unwatch" => episode_unwatch(&mut register, &at, &covering, now)?,
                    _ => unreachable!(),
                }
            }
            if stored_video
                .as_ref()
                .and_then(|document| document.get("register"))
                != Some(&Value::Object(register.clone()))
            {
                document.insert("register".into(), Value::Object(register));
                changed.push(Value::Object(document));
            }
        }
        _ => return Err("invalid_write".into()),
    }
    Ok(json!({"documents": changed}))
}

pub fn video_state(
    title: Option<&Value>,
    group: Option<&Value>,
    video_document: &Value,
    now: i64,
) -> Result<Value, String> {
    let (video_identity, video_document) = checked(video_document)?;
    if video_identity.kind != Kind::Video {
        return Err("invalid_document".into());
    }
    let title = title.map(checked).transpose()?;
    let group = group.map(checked).transpose()?;
    if title
        .as_ref()
        .is_some_and(|(identity, _)| identity.content != video_identity.content)
        || group
            .as_ref()
            .is_some_and(|(identity, _)| identity.group != video_identity.group)
    {
        return Err("identity_mismatch".into());
    }
    let covering = resets(
        title.as_ref().map(|(_, document)| document),
        group.as_ref().map(|(_, document)| document),
    );
    watch::episode_state(
        video_document.get("register").unwrap_or(&json!({})),
        &covering,
        now,
    )
}

fn tmdb_content(title: &Value) -> Result<ContentIdentity, String> {
    let media_type = title
        .get("type")
        .and_then(Value::as_str)
        .filter(|value| matches!(*value, "movie" | "tv"))
        .ok_or("invalid_title")?;
    let id = doc::safe_u64(&title["id"])
        .filter(|id| *id > 0)
        .ok_or("invalid_title")?;
    Ok(ContentIdentity {
        namespace: "tmdb".into(),
        media_type: media_type.into(),
        id: id.to_string(),
    })
}

fn push_migrated(out: &mut BTreeMap<String, Value>, document: Value) -> Result<(), String> {
    let name = name(&document)?;
    let merged = match out.remove(&name) {
        Some(stored) => doc_merge(&stored, &document)?,
        None => document,
    };
    out.insert(name, merged);
    Ok(())
}

/// Deterministically rewrite format-4 TMDB documents to format 6. The result is already sorted by logical name and
/// can be committed with minimum 6 in the same generation change; no format-4 row is emitted.
pub fn migrate(documents: &[Value]) -> Result<Value, String> {
    let mut out = BTreeMap::new();
    for source in documents {
        let (legacy, document) = library_v4::checked(source)?;
        let content_id = tmdb_content(&document["title"])?;
        match legacy.kind {
            doc::Kind::Title => {
                let title_identity = Identity {
                    kind: Kind::Title,
                    content: content_id.clone(),
                    video: None,
                    group: None,
                    provider: None,
                    account: None,
                };
                let mut title = title_identity.members();
                for (key, value) in &document {
                    if matches!(
                        key.as_str(),
                        "format" | "kind" | "title" | "resume" | "watch" | "episodesReset"
                    ) {
                        continue;
                    }
                    title.insert(key.clone(), value.clone());
                }
                if let Some(reset) = document.get("episodesReset") {
                    title.insert("videosReset".into(), reset.clone());
                }
                push_migrated(&mut out, Value::Object(title))?;
                if content_id.media_type == "movie"
                    && (document.contains_key("resume") || document.contains_key("watch"))
                {
                    let video_id = VideoIdentity {
                        content: content_id.clone(),
                        id: "movie".into(),
                    };
                    let identity = Identity {
                        kind: Kind::Video,
                        content: content_id,
                        video: Some(video_id),
                        group: None,
                        provider: None,
                        account: None,
                    };
                    let mut video = identity.members();
                    let mut register = document
                        .get("watch")
                        .and_then(Value::as_object)
                        .cloned()
                        .unwrap_or_else(default_register);
                    if let Some(resume) = document.get("resume") {
                        register.insert("progress".into(), resume.clone());
                    }
                    video.insert("register".into(), Value::Object(register));
                    push_migrated(&mut out, Value::Object(video))?;
                }
            }
            doc::Kind::Season => {
                let season = legacy.season.ok_or("invalid_document")?;
                let group_id = VideoIdentity {
                    content: content_id.clone(),
                    id: format!("season:{season}"),
                };
                let extensions: Map<String, Value> = document
                    .iter()
                    .filter(|(key, _)| {
                        !matches!(
                            key.as_str(),
                            "format" | "kind" | "title" | "season" | "seasonReset" | "episodes"
                        )
                    })
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect();
                if document.contains_key("seasonReset") || !extensions.is_empty() {
                    let identity = Identity {
                        kind: Kind::Group,
                        content: content_id.clone(),
                        video: None,
                        group: Some(group_id.clone()),
                        provider: None,
                        account: None,
                    };
                    let mut group = identity.members();
                    if let Some(reset) = document.get("seasonReset") {
                        group.insert("videosReset".into(), reset.clone());
                    }
                    group.extend(extensions);
                    push_migrated(&mut out, Value::Object(group))?;
                }
                for (episode, register) in document
                    .get("episodes")
                    .and_then(Value::as_object)
                    .into_iter()
                    .flatten()
                {
                    if !doc::valid_episode_key(episode) {
                        continue;
                    }
                    let video_id = VideoIdentity {
                        content: content_id.clone(),
                        id: format!("episode:{season}:{episode}"),
                    };
                    let identity = Identity {
                        kind: Kind::Video,
                        content: content_id.clone(),
                        video: Some(video_id),
                        group: Some(group_id.clone()),
                        provider: None,
                        account: None,
                    };
                    let mut video = identity.members();
                    video.insert("register".into(), register.clone());
                    push_migrated(&mut out, Value::Object(video))?;
                }
            }
            doc::Kind::Delivery => {
                let provider = legacy.provider.clone();
                let account = legacy.account.clone();
                let entries = document
                    .get("entries")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                let extensions: Map<String, Value> = document
                    .iter()
                    .filter(|(key, _)| {
                        !matches!(
                            key.as_str(),
                            "format"
                                | "kind"
                                | "provider"
                                | "account"
                                | "title"
                                | "season"
                                | "entries"
                        )
                    })
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect();
                let mut title_entries = Map::new();
                for (key, entry) in entries {
                    if matches!(key.as_str(), "list" | "rating") {
                        title_entries.insert(key, entry);
                        continue;
                    }
                    let video_id = if content_id.media_type == "movie" && key == "watch" {
                        Some(VideoIdentity {
                            content: content_id.clone(),
                            id: "movie".into(),
                        })
                    } else {
                        legacy
                            .season
                            .filter(|_| doc::valid_episode_key(&key))
                            .map(|season| VideoIdentity {
                                content: content_id.clone(),
                                id: format!("episode:{season}:{key}"),
                            })
                    };
                    if let Some(video_id) = video_id {
                        let identity = Identity {
                            kind: Kind::Delivery,
                            content: content_id.clone(),
                            video: Some(video_id),
                            group: None,
                            provider: provider.clone(),
                            account: account.clone(),
                        };
                        let mut delivery = identity.members();
                        delivery.extend(extensions.clone());
                        delivery.insert("entries".into(), json!({"watch": entry}));
                        push_migrated(&mut out, Value::Object(delivery))?;
                    }
                }
                if !title_entries.is_empty() {
                    let identity = Identity {
                        kind: Kind::Delivery,
                        content: content_id,
                        video: None,
                        group: None,
                        provider,
                        account,
                    };
                    let mut delivery = identity.members();
                    delivery.extend(extensions);
                    delivery.insert("entries".into(), Value::Object(title_entries));
                    push_migrated(&mut out, Value::Object(delivery))?;
                }
            }
        }
    }
    Ok(
        json!({"identityVersion": IDENTITY_VERSION, "minimum": WIRE_MINIMUM, "documents": out.into_values().collect::<Vec<_>>() }),
    )
}

/// Profiles-v1's one-time Kid approval rewrite. Every extension and stamped entry is preserved; only the format,
/// schema and canonical TMDB key change. Addon approvals are already born as `c1:` keys after activation.
pub fn migrate_approvals(document: &Value) -> Result<Value, String> {
    let mut migrated = document.as_object().cloned().ok_or("invalid_approvals")?;
    if migrated.get("format").and_then(Value::as_u64) != Some(4)
        || migrated.get("schema").and_then(Value::as_u64) != Some(1)
        || migrated.get("kind").and_then(Value::as_str) != Some("kid-title-approvals")
    {
        return Err("invalid_approvals".into());
    }
    let approvals = migrated
        .get("approvals")
        .and_then(Value::as_object)
        .ok_or("invalid_approvals")?;
    let mut rewritten = Map::new();
    for (legacy, entry) in approvals {
        let (media_type, id) = legacy.split_once(':').ok_or("invalid_title_key")?;
        if !matches!(media_type, "movie" | "tv")
            || id.parse::<u64>().ok().filter(|id| *id > 0).is_none()
            || id
                .parse::<u64>()
                .is_ok_and(|number| number.to_string() != id)
        {
            return Err("invalid_title_key".into());
        }
        let key = ContentIdentity {
            namespace: "tmdb".into(),
            media_type: media_type.into(),
            id: id.into(),
        }
        .key()?;
        rewritten.insert(key, entry.clone());
    }
    migrated.insert("format".into(), json!(FORMAT));
    migrated.insert("schema".into(), json!(2));
    migrated.insert("approvals".into(), Value::Object(rewritten));
    Ok(Value::Object(migrated))
}

pub fn name(document: &Value) -> Result<String, String> {
    identity(document.as_object().ok_or("invalid_document")?)?.name()
}

pub fn tracker(primary: &Value, external: &[Value], supported: &[String]) -> Result<Value, String> {
    let primary = content(primary)?;
    let supported: BTreeSet<&str> = supported.iter().map(String::as_str).collect();
    let deliver = |identity: &ContentIdentity| {
        json!(format!(
            "deliver:{}:{}:{}",
            identity.namespace, identity.media_type, identity.id
        ))
    };
    if supported.contains(primary.namespace.as_str()) && primary.media_type != "live" {
        return Ok(deliver(&primary));
    }
    let candidates: Vec<ContentIdentity> = external
        .iter()
        .map(content)
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .filter(|identity| {
            supported.contains(identity.namespace.as_str()) && identity.media_type != "live"
        })
        .collect();
    Ok(if candidates.len() == 1 {
        deliver(&candidates[0])
    } else {
        json!("skipped:unsupported_identity")
    })
}

pub fn wire_gate(client: u64, minimum: u64) -> Value {
    if minimum >= WIRE_MINIMUM && client < WIRE_MINIMUM {
        json!({"status": 426, "error": "upgrade_required", "min": WIRE_MINIMUM})
    } else {
        json!({"status": 200, "minimum": minimum})
    }
}

/// Apply one already-authenticated identity-v1 receipt. Opening/routing remains transport-owned; this returns the
/// exact format-6 progress/play document plus the replay setting that the caller commits in the same batch.
pub fn apply_receipt(receipt: &Value, device: &str) -> Result<Value, String> {
    if receipt.get("identityVersion").and_then(Value::as_u64) != Some(IDENTITY_VERSION) {
        return Err("wrong_identity_version".into());
    }
    let video_id = video(receipt.get("video").ok_or("invalid_receipt")?)?;
    let ended_at = doc::safe_u64(&receipt["endedAt"]).ok_or("invalid_receipt")?;
    let position = doc::safe_u64(&receipt["positionSeconds"]).ok_or("invalid_receipt")?;
    let duration = doc::safe_u64(&receipt["durationSeconds"])
        .filter(|duration| *duration > 0)
        .ok_or("invalid_receipt")?;
    if position > duration || device.len() != 16 || !lower_hex_32(&format!("{device}{device}")) {
        return Err("invalid_receipt".into());
    }
    let completed = receipt
        .get("completed")
        .and_then(Value::as_bool)
        .ok_or("invalid_receipt")?;
    let value = if completed {
        1.0
    } else {
        position as f64 / duration as f64
    };
    let identity = Identity {
        kind: Kind::Video,
        content: video_id.content.clone(),
        video: Some(video_id),
        group: None,
        provider: None,
        account: None,
    };
    let mut document = identity.members();
    let mut register = default_register();
    register.insert(
        "progress".into(),
        json!({"value": value, "at": [ended_at, 0, device], "viewing": 0, "seconds": position}),
    );
    if completed {
        register.insert("plays".into(), json!({"0": ended_at}));
    }
    document.insert("register".into(), Value::Object(register));
    let id = receipt
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| lower_hex_32(id))
        .ok_or("invalid_receipt")?;
    Ok(json!({
        "document": document,
        "replay": {"name": "set:playback-receipts-applied", "id": id},
    }))
}
