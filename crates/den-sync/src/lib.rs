//! Pure library state and delivery decisions. No clocks, storage, network, credentials, or async runtime.
//! All time and provider facts arrive as inputs; bindings return the same versioned JSON envelope.

mod assistant;
#[cfg(feature = "audio-pick")]
mod audio;
mod delivery;
mod downloads;
mod episodes;
mod events;
mod headings;
mod index;
mod library_v4;
mod new_episodes;
mod preferences;
mod profiles;
mod projection;
mod recovery;
mod series;
mod sources;
mod subtitles;
mod watch;
mod web_core;
mod wire;

use serde::Deserialize;
use serde_json::{json, Value};

// Whole-library operations keep the boundary bounded, but large enough for den-edge's 32 MiB stored-library limit
// plus JSON field names and request framing.
const MAX_REQUEST_BYTES: usize = 64 * 1024 * 1024;

#[cfg(feature = "audio-pick")]
pub use audio::{audio_pick, AudioPick, AudioReason, AudioTrack};
pub use delivery::{decide, Action, Command, Decision, Kind, Remote, RemoteRating, RemoteTime};
pub use downloads::{
    download_cancel_safe, download_escalate, download_merge, download_next, download_prune,
    download_retry, download_status, rank_releases, RaceState,
};
pub use episodes::episode_mark;
pub use events::commands;
pub use headings::{normalize_v1 as heading_v1, Heading, HeadingArgument};
#[cfg(feature = "library-columns")]
pub use library_v4::columns::{
    Airing as ColumnsAiring, Answer as ColumnsAnswer, Applied as ColumnsApplied,
    Columns as LibraryColumns, Layouts as ColumnsLayouts,
};
pub use new_episodes::{new_episodes, COMING_UP_DAYS, FRESH_DAYS};
pub use preferences::{
    interface_language_v1 as preferences_interface_language_v1,
    subtitle_v1 as preferences_subtitle_v1,
};
pub use profiles::{
    apply as profiles_apply, approvals_merge, approvals_validate,
    construct_directory as profiles_construct_directory, create_next as profiles_create_next,
    household_audit as profile_household_audit, household_write as profile_household_write,
    materialize as profiles_materialize, partition_preferences as profiles_partition_preferences,
    policy_relation, profiles_merge, profiles_validate, reset_next as profiles_reset_next,
    seed_preferences as profiles_seed_preferences, snapshot_digest as profiles_snapshot_digest,
    validate_input as profiles_validate_input,
};
pub use series::{
    aired_episodes, continue_entry, continue_row, continue_target, episode_after, is_aired,
    series_state, ContinueInput, ContinueMark, Coord, DatedEpisode, Finished, LastPlayed,
    SeasonCount, UPCOMING_DAYS,
};
pub use sources::{outcome as source_outcome, wait as source_wait};
pub use subtitles::pick as subtitle_pick;
pub use watch::{lease, receipt_row_name, watch_row_name};
pub use wire::{capture, merge, Stamp};

/// The former typed core boundary, kept in tests as a parity oracle for the compact boundary.
#[cfg(test)]
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Request {
    Name {
        row: Value,
    },
    Newest {
        row: Value,
    },
    Merge {
        a: Value,
        b: Value,
    },
    Capture {
        before: Value,
        after: Value,
        at: Stamp,
        id: String,
    },
    #[cfg(feature = "tracker-delivery")]
    Commands {
        event: Value,
        current: Value,
    },
    EpisodeMark {
        row: Value,
        mark: Value,
        /// Absent means "reconstructed", which is the conservative reading.
        #[serde(default)]
        authoritative: bool,
    },
    AiredEpisodes {
        seasons: Vec<SeasonCount>,
        last_aired: Option<Coord>,
    },
    SeriesState {
        seasons: Vec<SeasonCount>,
        last_aired: Option<Coord>,
        watched: Vec<Coord>,
    },
    EpisodeAfter {
        seasons: Vec<SeasonCount>,
        last_aired: Option<Coord>,
        at: Coord,
    },
    ContinueTarget {
        seasons: Vec<SeasonCount>,
        last_aired: Option<Coord>,
        last_played: Option<LastPlayed>,
    },
    /// The request's own fields are the input's (`tagged` reads it from the whole request, `op` ignored).
    ContinueEntry(ContinueInput),
    /// The whole Continue Watching row: every started series' `continue_entry` input and every in-progress film.
    #[cfg(feature = "library-columns")]
    ContinueRow(Value),
    /// The followed series, their new episodes and Coming up, from the library's facts and den-atlas's dates.
    NewEpisodes(Value),
    Issue {
        last: Stamp,
        seen: Option<Stamp>,
        now: i64,
        device: String,
    },
    #[cfg(feature = "tracker-delivery")]
    Decide {
        command: Command,
        remote: Remote,
    },
    /// Library v4 §7: an episode's state from its series title and season documents.
    EpisodeStateV4 {
        #[serde(default)]
        title: Option<Value>,
        #[serde(default)]
        season: Option<Value>,
        episode: Value,
        now: i64,
    },
    /// Library v4 §7: every canonical episode register in one season, with one fixed `now` and reset context.
    SeasonStateV4 {
        #[serde(default)]
        title: Option<Value>,
        #[serde(default)]
        season: Option<Value>,
        now: i64,
    },
    /// Library v4 §7: a film's state from its title document.
    FilmStateV4 {
        title: Value,
        now: i64,
    },
    /// Library v4 §9: also the entry it replaces (absent or null for none), whose lasting elements it keeps.
    #[cfg(feature = "tracker-delivery")]
    SettleV4 {
        outcome: Value,
        built_from: Value,
        order: Value,
        #[serde(default)]
        entry: Option<Value>,
    },
    Lease {
        input: Value,
    },
    /// Library v4 §11: held documents and kept ops on the new log.
    WriteBackV4 {
        documents: Vec<Value>,
        #[serde(default)]
        kept: Vec<Value>,
        log: Vec<Value>,
        now: i64,
    },
    /// Library v4 §4: a row's opened plaintext (base64) → document, JSON row, unreadable or newer.
    DocDecode {
        plaintext: String,
        #[serde(default)]
        name: Option<String>,
    },
    /// Library v4 §4: document → plaintext (base64url), or `too_large` (224 KiB for a §8 write, else 256 KiB).
    DocEncode {
        document: Value,
        #[serde(default)]
        write: bool,
    },
    DocName {
        document: Value,
    },
    /// Library v4 §4 *Unreadable rows*: whether a compaction may remove `unreadable` rows of the `rows` read through
    /// its base.
    CompactionGuard {
        unreadable: u64,
        rows: u64,
    },
    DocMerge {
        a: Value,
        b: Value,
    },
    /// Profiles v1: validate one logical profile-directory document without reading any external state.
    ProfilesValidate {
        document: Value,
        #[serde(default)]
        stored: bool,
    },
    /// Profiles v1: converge two valid versions of one profile-directory document.
    #[cfg(feature = "profile-admin")]
    ProfilesMerge {
        a: Value,
        b: Value,
    },
    /// Profiles v1: construct one owner-authorized directory edit from caller-issued identity, key, and stamp input.
    ProfilesApply {
        document: Value,
        operation: String,
        profile: String,
        #[serde(default)]
        entry: Option<Value>,
        #[serde(default)]
        value: Option<Value>,
        #[serde(default)]
        at: Option<Value>,
    },
    /// Profiles v1: turn one stored-valid directory into canonical library-v4 document bytes.
    #[cfg(feature = "profile-admin")]
    ProfilesMaterialize {
        document: Value,
    },
    /// Profiles v1: choose the next crash-safe persistent Kid creation effect.
    #[cfg(feature = "profile-admin")]
    ProfilesCreateNext {
        input: Value,
    },

    /// Profiles v1: construct and stored-validate the initial Owner-only directory.
    ProfilesConstructDirectory {
        input: Value,
    },
    /// Profiles v1: canonical `source` and `owner` snapshot digests.
    ProfilesSnapshotDigest {
        kind: String,
        input: Value,
    },

    /// Profiles v1: choose the next compound reset/revocation effect from validated move observations.
    #[cfg(feature = "profile-admin")]
    ProfilesResetNext {
        input: Value,
    },
    /// Profiles v1: partition preferences for supported browser-local household conversion.
    ProfilesPartitionPreferences {
        values: Value,
    },
    /// Profiles v1 §6.2: the `set:prefs` values a profile library is given from an older household's.
    ProfilesSeedPreferences {
        input: Value,
    },
    /// Preferences v1: read or atomically encode Automatic, Off, or one subtitle language.
    PreferencesSubtitleV1 {
        operation: String,
        #[serde(default)]
        values: Option<Value>,
        #[serde(default)]
        choice: Option<Value>,
    },
    /// Preferences v1: read or atomically encode the synced interface language.
    PreferencesInterfaceLanguageV1 {
        operation: String,
        #[serde(default)]
        values: Option<Value>,
        #[serde(default)]
        language: Option<String>,
    },
    /// Headings v1: validate a semantic heading or safely normalize a legacy string.
    HeadingV1 {
        heading: Value,
    },
    /// Profiles v1 §8: whether one row (`{name[, values]}`) may be written to a profile-aware household.
    ProfileHouseholdWrite {
        row: Value,
    },
    /// Profiles v1 §8: the same rule over stored household rows, answering which to remove and rewrite.
    ProfileHouseholdAudit {
        rows: Value,
    },
    /// Profiles v1: translate the legacy Owner maturity ceiling into the normalized policy.
    ProfilePolicyNormalizeLegacy {
        legacy: Option<String>,
    },
    /// Profiles v1: decide one title maturity signal against one normalized policy.
    ProfilePolicyAllows {
        policy: Value,
        #[serde(default, rename = "minimumAge")]
        minimum_age: Option<Value>,
        #[serde(default, rename = "explicitApproval")]
        explicit_approval: bool,
    },
    /// Profiles v1: compare policies in their product partial order.
    ProfilePolicyRelation {
        a: Value,
        b: Value,
    },
    /// Profiles v1: validate a per-Kid approval document in its directory/name context.
    KidTitleApprovalsValidate {
        #[serde(rename = "logicalName")]
        logical_name: String,
        document: Value,
        directory: Value,
    },
    /// Profiles v1: converge two versions of a per-Kid approval document.
    KidTitleApprovalsMerge {
        #[serde(rename = "logicalName")]
        logical_name: String,
        a: Value,
        b: Value,
        directory: Value,
    },
    TitleState {
        title: Value,
        now: i64,
    },
    /// Whole-library lists (Home's inputs, Continue Watching, Seen history, the watchlist, the newest stamp, the
    /// assistant projection's lists) from the documents, read once.
    #[cfg(feature = "library-columns")]
    LibraryColumns {
        documents: Vec<Value>,
        queries: Vec<String>,
        now: i64,
        #[serde(default)]
        layouts: Option<Value>,
        #[serde(default)]
        airing: Option<Value>,
    },
    /// Library v4 §8: one write on the documents it touches → the documents to write.
    ApplyWrite {
        write: Value,
        target: Value,
        #[serde(default)]
        title: Option<Value>,
        #[serde(default)]
        seasons: Vec<Value>,
        #[serde(default)]
        receipts: Vec<Value>,
        now: i64,
    },
    /// Library v4 §9 *Fit before sending*.
    #[cfg(feature = "tracker-delivery")]
    DeliveryWrite {
        #[serde(default)]
        document: Option<Value>,
        #[serde(default)]
        identity: Value,
        commands: Vec<Value>,
    },
    /// Library v4 §17: two versions of one `set:download:<content>` row.
    DownloadMerge {
        a: Value,
        b: Value,
    },
    /// Library v4 §17: one den-scout answer (or none yet) for a download row.
    DownloadStatus {
        row: Value,
        #[serde(default)]
        answer: Option<Value>,
        #[serde(default)]
        clock: Option<Value>,
        now: i64,
    },
    /// Library v4 §17: the release a stalled download moves on to, from a fresh resolve.
    DownloadNext {
        row: Value,
        #[serde(default)]
        releases: Vec<Value>,
        resolution: String,
        #[serde(default)]
        complete: bool,
    },
    /// Library v4 §17: whether an exhausted download searches again now, and when.
    DownloadRetry {
        row: Value,
        now: i64,
    },
    /// Library v4 §17: whether a row's release may be cancelled at the debrid, given every other download row.
    DownloadCancelSafe {
        row: Value,
        #[serde(default)]
        rows: Vec<Value>,
        /// One of the row's race releases, instead of its `release`.
        #[serde(default)]
        identity: Option<String>,
    },
    /// Library v4 §17: one pass of a download's race — what to take, add and cancel. Row-free, so den-hearth calls it.
    DownloadEscalate {
        #[serde(default)]
        releases: Vec<Value>,
        #[serde(default)]
        original: Option<String>,
        #[serde(default)]
        preferred: Option<String>,
        #[serde(default)]
        tried: Vec<String>,
        #[serde(default)]
        in_flight: Vec<Value>,
        #[serde(default)]
        stage: i64,
        stage_at: i64,
        started_at: i64,
        #[serde(default)]
        capped_at: Option<i64>,
        now: i64,
    },
    /// Library v4 §17: the live download rows to tombstone now.
    DownloadPrune {
        rows: Vec<Value>,
        #[serde(default)]
        states: serde_json::Map<String, Value>,
        /// By row name: whether the caller's own library holds that row's episode or film as watched — never
        /// the series' standing, which says nothing about one episode.
        #[serde(default)]
        watched: serde_json::Map<String, Value>,
        now: i64,
    },
    /// Library v4 §17: the TV's release ranking — play order, the quality badge's release, and a download's pick.
    RankReleases {
        releases: Vec<Value>,
        #[serde(default)]
        original: Option<String>,
        #[serde(default)]
        preferred: Option<String>,
        #[serde(default)]
        tried: Vec<String>,
    },
    /// The audio track a playback starts on, from the session's kept language and the wanted ones.
    #[cfg(feature = "audio-pick")]
    AudioPick {
        tracks: Vec<AudioTrack>,
        #[serde(default)]
        kept: Option<String>,
        #[serde(default)]
        wanted: Vec<String>,
    },
    WatchName {
        media: String,
        id: u64,
        season: u64,
        episode: u64,
    },
    ReceiptName {
        provider: String,
        account: String,
        target: String,
    },
    Retry {
        attempts: u32,
        now: u64,
        retry_after: Option<u64>,
    },
    /// den#723: a title's source lookup replies → its result, the list to show, and whether it may fade the title.
    SourceOutcome(serde_json::Map<String, Value>),
    /// den#723: how long a source lookup has waited → its phase, and when its one automatic retry runs.
    SourceWait(serde_json::Map<String, Value>),
    /// den-edge#1480: the subtitle a playback turns on by itself, from the viewer's setting, the audio and the tracks.
    SubtitlePick(serde_json::Map<String, Value>),
    /// Recovery code §2: 22 random bytes (hex) from the platform's CSPRNG → `{code, data}`.
    RecoveryCode {
        random: String,
    },
    /// Recovery code §2: typed text → `{data}`, or `mistyped` / `checksum`, before any derivation or request.
    RecoveryRead {
        text: String,
    },
    /// Recovery code §3: data characters → `{locator, wrapKey}` (hex). One Argon2id at 64 MiB: run it off the main
    /// thread.
    #[cfg(feature = "recovery-kdf")]
    RecoveryDerive {
        data: String,
    },
}

/// The assistant ops (den-spec `wire/assistant-v1.md`), apart from the rest so the web can load them as a module of
/// their own (`evaluate_assistant`): they carry the assistant crypto, which every other op leaves out. `merge` of the
/// assistant rows stays with the other ops, since every row merges there.
// The variant names are the wire op names (`assistant_keygen_dropbox`, ...), so the shared prefix stays.
#[allow(clippy::enum_variant_names)]
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum AssistantRequest {
    /// Assistant v1 §4: 32 random bytes (hex) → a drop-box key and the `set:assistant` setting holding it.
    AssistantKeygenDropbox { random: String },
    /// Assistant v1 §8: the drop-box public key den-edge should hold for a `set:assistant` row, or null.
    AssistantDropbox {
        #[serde(default)]
        assistant: Option<Value>,
    },
    /// Assistant v1 §4: 32 random bytes (hex) and the consent → a grant key and its `set:assistant-grants` setting.
    AssistantKeygenGrant {
        random: String,
        client: String,
        ops: Vec<String>,
        cap: u64,
        now: u64,
    },
    /// Assistant v1 §5: a grant's setting value with `revokedAt` set.
    AssistantRevoke {
        grant: String,
        value: Value,
        now: u64,
    },
    /// Assistant v1 §5: a grant's setting value with `expiresAt` moved to `now` + 30 days.
    AssistantRenew {
        grant: String,
        value: Value,
        now: u64,
    },
    /// Assistant v1 §5, §15: the grants a `set:assistant-grants` row holds and the read records a `set:assistant-read`
    /// row holds, with their state, for Settings.
    AssistantGrants {
        #[serde(default)]
        grants: Option<Value>,
        #[serde(default)]
        read: Option<Value>,
        #[serde(default)]
        play: Option<Value>,
        #[serde(default, rename = "localRevoked")]
        local_revoked: Vec<String>,
        now: u64,
    },
    /// Assistant v1 §6: a sealed request against the library's three assistant rows and the device's own records →
    /// accept or reject.
    AssistantOpen {
        library: String,
        device: String,
        sealed: String,
        #[serde(default)]
        assistant: Option<Value>,
        #[serde(default)]
        grants: Option<Value>,
        #[serde(default)]
        applied: Option<Value>,
        #[serde(default, rename = "localRevoked")]
        local_revoked: Vec<String>,
        #[serde(default, rename = "localApplied")]
        local_applied: serde_json::Map<String, Value>,
        /// §16: the play row, the queue drained (`library`, the default, or `tv`), and for `tv` when the TV last woke.
        #[serde(default)]
        play: Option<Value>,
        #[serde(default)]
        queue: Option<String>,
        #[serde(default, rename = "awakeSince")]
        awake_since: Option<u64>,
        now: u64,
    },
    /// Assistant v1 §16: a connection's `set:assistant-play` record.
    AssistantKeygenPlay {
        grant: String,
        client: String,
        now: u64,
    },
    /// Assistant v1 §15: 32 random bytes (hex) → a grant key and id with no grants row setting, for a read-only
    /// connection.
    AssistantGrantKey { random: String },
    /// Assistant v1 §15: 32 random bytes (hex) → a connection's read key and its `set:assistant-read` record.
    AssistantKeygenRead {
        grant: String,
        random: String,
        client: String,
        now: u64,
    },
    /// Assistant v1 §5: the applied entries to drop, from the row and the device's own record.
    AssistantPrune {
        #[serde(default)]
        applied: Option<Value>,
        #[serde(default, rename = "localApplied")]
        local_applied: serde_json::Map<String, Value>,
        now: u64,
    },
    /// Playback receipt v1: a sealed Hearth completion observation against the household drop-box keys and the
    /// receipt replay row → the ordinary progress write and its replay record, or a closed rejection reason.
    PlaybackReceiptOpen {
        library: String,
        device: String,
        sealed: String,
        #[serde(default)]
        assistant: Option<Value>,
        #[serde(default)]
        applied: Option<Value>,
        #[serde(default, rename = "localApplied")]
        local_applied: serde_json::Map<String, Value>,
        now: u64,
    },
}

/// Assistant v1 §15: the library's documents → the projection for every live read grant, sealed, and the read grants
/// whose projection den-edge should drop. Read apart from `AssistantRequest`: an internally tagged enum buffers its
/// fields, so it cannot leave the documents and layouts as slices of the request. Each is parsed only when it is used
/// (`projection::lists`), so the whole library is never held as `Value`s at once.
#[derive(Deserialize)]
struct ProjectionRequest<'a> {
    library: String,
    #[serde(default, borrow)]
    documents: Vec<&'a serde_json::value::RawValue>,
    #[serde(default, borrow)]
    layouts: std::collections::BTreeMap<String, &'a serde_json::value::RawValue>,
    head: u64,
    #[serde(default)]
    read: Option<Value>,
    #[serde(default)]
    grants: Option<Value>,
    /// The `set:prefs` row, for the projection's hide rules.
    #[serde(default)]
    prefs: Option<Value>,
    #[serde(default, rename = "localRevoked")]
    local_revoked: Vec<String>,
    random: String,
    now: u64,
    /// `LibraryColumns::assistant`'s lists, in place of `documents` and `layouts`.
    #[serde(default)]
    lists: Option<Value>,
}

/// `assistant_projection`'s answer when `input` names it, else `None`.
fn projection_op(input: &str) -> Option<Result<Value, String>> {
    #[derive(Deserialize)]
    struct Op<'a> {
        #[serde(borrow)]
        op: std::borrow::Cow<'a, str>,
    }
    // Every op comes through here: only one that could be a projection is parsed for its name.
    if !input.contains("assistant_projection") {
        return None;
    }
    if serde_json::from_str::<Op>(input).ok()?.op != "assistant_projection" {
        return None;
    }
    Some(
        serde_json::from_str::<ProjectionRequest>(input)
            .ok()
            // Refused as a whole when a document or layout is no JSON value (a number out of range, a lone surrogate),
            // as when they were parsed with the request: each is parsed and dropped, so only one is held at a time.
            .filter(|request| {
                request
                    .documents
                    .iter()
                    .chain(request.layouts.values())
                    .all(|d| serde_json::from_str::<Value>(d.get()).is_ok())
            })
            .ok_or_else(|| "invalid_request".to_string())
            .and_then(|request| {
                assistant::projection(
                    &projection::Library {
                        library: &request.library,
                        documents: &request.documents,
                        layouts: &request.layouts,
                        head: request.head,
                        prefs: request.prefs.as_ref(),
                        lists: request.lists.as_ref(),
                    },
                    request.read.as_ref(),
                    request.grants.as_ref(),
                    &request.local_revoked,
                    &request.random,
                    request.now,
                )
            }),
    )
}

/// Library v4 §9 `pending_targets_v4`: the documents, delivery documents included, and the account's `set:deliver`
/// facts.
#[cfg(feature = "tracker-delivery")]
#[derive(Deserialize)]
struct PendingTargetsRequest<'a> {
    #[serde(borrow)]
    documents: Vec<&'a serde_json::value::RawValue>,
    deliver: Value,
    now: i64,
}

/// The answer, enveloped, of an op Den Web sends a whole library to, when `input` names one, else `None`. They are
/// read apart from `Request` for the reason `ProjectionRequest` is: each document or row stays a slice of the request
/// until it is used. Their answers are written straight from what they hold, not built as `Value`s first.
fn library_op(input: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Op<'a> {
        #[serde(borrow)]
        op: std::borrow::Cow<'a, str>,
    }
    #[derive(serde::Serialize)]
    struct Answer<T> {
        ok: T,
        version: u8,
    }
    fn answer<T: serde::Serialize>(result: Result<T, String>) -> String {
        match result {
            Ok(ok) => serde_json::to_string(&Answer { ok, version: 1 })
                .expect("an answer always serializes"),
            Err(error) => envelope(Err(error)),
        }
    }
    fn read<'a, T: Deserialize<'a>>(input: &'a str) -> Result<T, String> {
        serde_json::from_str(input).map_err(|_| "invalid_request".to_string())
    }
    const OPS: [&str; 1] = ["pending_targets_v4"];
    if bounded(input).is_err() || !OPS.iter().any(|op| input.contains(op)) {
        return None;
    }
    let op = serde_json::from_str::<Op>(input).ok()?.op;
    Some(match &*op {
        #[cfg(feature = "tracker-delivery")]
        "pending_targets_v4" => answer(read(input).and_then(|r: PendingTargetsRequest| {
            library_v4::delivery::pending(
                r.documents
                    .iter()
                    .map(|d| library_v4::delivery::Source::Raw(d)),
                &r.deliver,
                r.now,
            )
        })),
        _ => return None,
    })
}

/// Versioned, non-throwing FFI boundary. An error is never an empty snapshot or an acknowledgement.
///
/// Every op, the assistant's included: the native binding's one entry. The web splits it in two, `evaluate_core` and
/// `evaluate_assistant`, so the assistant crypto loads only where it is used.
pub fn evaluate(input: &str) -> String {
    if let Some(answer) = library_op(input) {
        return answer;
    }
    envelope(bounded(input).and_then(|()| {
        if let Some(answer) = projection_op(input) {
            return answer;
        }
        // Receipt secrets must reach their wiping parser without first being copied into the generic Value tree.
        if let Some(request) = playback_receipt_v2_input(input)? {
            return run_playback_receipts_v2(request.as_str(input));
        }
        match web_core::run(input) {
            Err(error) if error == "assistant_module" => match tagged::<AssistantRequest>(input) {
                Ok(request) => run_assistant(request),
                Err(_) => Err("invalid_request".into()),
            },
            answer => answer,
        }
    }))
}

#[cfg(test)]
fn evaluate_legacy(input: &str) -> String {
    if let Some(answer) = library_op(input) {
        return answer;
    }
    envelope(bounded(input).and_then(|()| {
        if let Some(answer) = projection_op(input) {
            return answer;
        }
        if let Some(request) = playback_receipt_v2_input(input)? {
            return run_playback_receipts_v2(request.as_str(input));
        }
        match tagged::<Request>(input) {
            Ok(request) => run(request),
            Err(_) => match tagged::<AssistantRequest>(input) {
                Ok(request) => run_assistant(request),
                Err(_) => Err("invalid_request".into()),
            },
        }
    }))
}

/// Every op but the assistant's: the web's main module. An assistant op is `assistant_module`, so a caller that sent
/// it to the wrong module says so rather than `invalid_request`.
pub fn evaluate_core(input: &str) -> String {
    if let Some(answer) = library_op(input) {
        return answer;
    }
    envelope(bounded(input).and_then(|()| run_core(input)))
}

/// Cold-open policy: import and merge stored facts, validate controls, render Home, and serve its immediate read
/// subscriptions. The `browser-startup` feature removes later browsing, actions, outbound work, maintenance, and
/// administrative operations from this build.
pub fn evaluate_startup(input: &str) -> String {
    envelope(bounded(input).and_then(|()| run_core(input)))
}

/// Deferred actions, outbound delivery, maintenance, and administrative policy. The `browser-deferred` feature removes
/// the cold-open import and projection arms.
pub fn evaluate_deferred(input: &str) -> String {
    if let Some(answer) = library_op(input) {
        return answer;
    }
    envelope(bounded(input).and_then(|()| run_core(input)))
}

/// Keep receipt secrets out of core-only Value trees. Browser callers load the assistant module; reduced Tizen
/// preserves the same explicit unsupported handoff without materializing authority, seed, or secret fields.
fn run_core(input: &str) -> Result<Value, String> {
    if playback_receipt_v2_scan(input)?.is_some() {
        Err("assistant_module".into())
    } else {
        web_core::run(input)
    }
}

/// The assistant and playback-receipt crypto ops alone: the web's lazy assistant module. They intentionally share
/// one HPKE graph; a second module would make clients which use both download and compile that graph twice.
pub fn evaluate_assistant(input: &str) -> String {
    envelope(bounded(input).and_then(|()| {
        if let Some(answer) = projection_op(input) {
            return answer;
        }
        if let Some(request) = playback_receipt_v2_input(input)? {
            run_playback_receipts_v2(request.as_str(input))
        } else {
            tagged::<AssistantRequest>(input)
                .map_err(|_| "invalid_request".to_string())
                .and_then(run_assistant)
        }
    }))
}

struct ReceiptV2Scan<'a> {
    escaped: [Option<&'a serde_json::value::RawValue>; 3],
}

struct ReceiptV2Fields<'a> {
    candidate_op: Option<&'a serde_json::value::RawValue>,
    escaped: [Option<&'a serde_json::value::RawValue>; 3],
    invalid: bool,
    operation_invalid: bool,
}

impl<'de> Deserialize<'de> for ReceiptV2Fields<'de> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct FieldsVisitor;

        impl<'de> serde::de::Visitor<'de> for FieldsVisitor {
            type Value = ReceiptV2Fields<'de>;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a receipt request object")
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut input: A,
            ) -> Result<Self::Value, A::Error> {
                // Receipt v2 has a finite top-level schema. A bitset rejects duplicate receipt fields without
                // linking an ordered set and cloned names into every core-only/Tizen build. Unknown fields remain
                // for the assistant parser to reject, preserving core's `assistant_module` handoff for them.
                let mut seen = 0_u32;
                let mut candidate_op = None;
                let mut escaped = [None; 3];
                let mut invalid = false;
                let mut operation_invalid = false;
                while let Some(name) = input.next_key::<String>()? {
                    let raw = input.next_value::<&'de serde_json::value::RawValue>()?;
                    let (bit, sensitive) = match name.as_str() {
                        "op" => (0, None),
                        "authority" => (1, Some(0)),
                        "random" => (2, Some(1)),
                        "secret" => (3, Some(2)),
                        "role" => (4, None),
                        "operation" => (5, None),
                        "response" => (6, None),
                        "household" => (7, None),
                        "route" => (8, None),
                        "binding" => (9, None),
                        "sealed" => (10, None),
                        "generation" => (11, None),
                        "kid" => (12, None),
                        "id" => (13, None),
                        "applied" => (14, None),
                        "device" => (15, None),
                        "now" => (16, None),
                        _ => continue,
                    };
                    let mask = 1_u32 << bit;
                    if seen & mask != 0 {
                        invalid = true;
                    }
                    seen |= mask;
                    if bit == 0
                        && (raw.get().contains("playback_receipt_v2_") || raw.get().contains("\\u"))
                    {
                        candidate_op = Some(raw);
                    }
                    if bit == 5 {
                        operation_invalid = !playback_receipt_v2_operation_is_duplicate_safe(raw);
                    }
                    if let Some(index) = sensitive {
                        if raw.get().starts_with('"') && raw.get().as_bytes().contains(&b'\\') {
                            escaped[index] = Some(raw);
                        }
                    }
                }
                Ok(ReceiptV2Fields {
                    candidate_op,
                    escaped,
                    invalid,
                    operation_invalid,
                })
            }
        }

        deserializer.deserialize_map(FieldsVisitor)
    }
}

/// Proof operations have a finite, flat schema. Reject duplicate known members in their borrowed raw bytes before
/// the allocating request parse can collapse them; unknown members and wrong value types remain the exact operation
/// validator's responsibility. This stays smaller than retaining the generic recursive exact-JSON visitor in browser
/// assistant and core/Tizen graphs.
fn playback_receipt_v2_operation_is_duplicate_safe(input: &serde_json::value::RawValue) -> bool {
    struct OperationFields;

    impl<'de> Deserialize<'de> for OperationFields {
        fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            struct FieldsVisitor;

            impl<'de> serde::de::Visitor<'de> for FieldsVisitor {
                type Value = OperationFields;

                fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    formatter.write_str("a receipt proof operation object")
                }

                fn visit_map<A: serde::de::MapAccess<'de>>(
                    self,
                    mut input: A,
                ) -> Result<Self::Value, A::Error> {
                    let mut seen = 0_u16;
                    while let Some(name) = input.next_key::<String>()? {
                        input.next_value::<serde::de::IgnoredAny>()?;
                        let bit = match name.as_str() {
                            "binding" => 0,
                            "generation" => 1,
                            "household" => 2,
                            "issuedAt" => 3,
                            "nonce" => 4,
                            "op" => 5,
                            "route" => 6,
                            "v" => 7,
                            "activity" => 8,
                            "kid" => 9,
                            "public" => 10,
                            "previousActivity" => 11,
                            "request" => 12,
                            "upTo" => 13,
                            _ => continue,
                        };
                        let mask = 1_u16 << bit;
                        if seen & mask != 0 {
                            return Err(serde::de::Error::custom("duplicate operation field"));
                        }
                        seen |= mask;
                    }
                    Ok(OperationFields)
                }
            }

            deserializer.deserialize_map(FieldsVisitor)
        }
    }

    serde_json::from_str::<OperationFields>(input.get()).is_ok()
}

enum ReceiptV2Input {
    Borrowed,
    Wiping(zeroize::Zeroizing<String>),
}

impl ReceiptV2Input {
    fn as_str<'a>(&'a self, original: &'a str) -> &'a str {
        match self {
            Self::Borrowed => original,
            Self::Wiping(normalized) => normalized,
        }
    }
}

/// Find a top-level v2 op without asking serde_json to decode ignored string fields into its ordinary scratch Vec.
/// The full duplicate-rejecting parse remains authoritative; this scan only chooses the privacy-safe parser.
fn playback_receipt_v2_scan(input: &str) -> Result<Option<ReceiptV2Scan<'_>>, String> {
    const INVALID: &str = "invalid_request";
    if !input.contains("playback_receipt_v2_") && !input.contains("\\u") {
        return Ok(None);
    }
    let fields = serde_json::from_str::<ReceiptV2Fields<'_>>(input).map_err(|_| INVALID)?;
    let Some(op) = fields.candidate_op else {
        return Ok(None);
    };
    let op = serde_json::from_str::<String>(op.get()).map_err(|_| INVALID)?;
    if !op.starts_with("playback_receipt_v2_") {
        return Ok(None);
    }
    if fields.invalid || op == "playback_receipt_v2_proof" && fields.operation_invalid {
        return Err(INVALID.into());
    }
    Ok(Some(ReceiptV2Scan {
        escaped: fields.escaped,
    }))
}

fn playback_receipt_v2_input(input: &str) -> Result<Option<ReceiptV2Input>, String> {
    let Some(scan) = playback_receipt_v2_scan(input)? else {
        return Ok(None);
    };
    let request = if scan.escaped.iter().all(Option::is_none) {
        ReceiptV2Input::Borrowed
    } else {
        let mut normalized = zeroize::Zeroizing::new(String::with_capacity(input.len()));
        let mut copied = 0;
        let mut escaped = scan.escaped;
        for _ in 0..escaped.len() {
            let Some((index, raw)) = escaped
                .iter()
                .enumerate()
                .filter_map(|(index, raw)| raw.map(|raw| (index, raw)))
                .min_by_key(|(_, raw)| raw.get().as_ptr())
            else {
                break;
            };
            let start = raw.get().as_ptr() as usize - input.as_ptr() as usize;
            let end = start + raw.get().len();
            normalized.push_str(&input[copied..start]);
            normalize_receipt_secret(raw.get().as_bytes(), &mut normalized)?;
            copied = end;
            escaped[index] = None;
        }
        normalized.push_str(&input[copied..]);
        ReceiptV2Input::Wiping(normalized)
    };
    Ok(Some(request))
}

fn normalize_receipt_secret(input: &[u8], output: &mut String) -> Result<(), String> {
    const INVALID: &str = "invalid_request";
    output.push('"');
    let mut at = 1;
    while at + 1 < input.len() {
        let byte = input[at];
        let decoded = if byte != b'\\' {
            byte
        } else {
            at += 1;
            match input.get(at) {
                Some(b'u') if at + 4 < input.len() => {
                    let hex = std::str::from_utf8(&input[at + 1..at + 5]).map_err(|_| INVALID)?;
                    at += 4;
                    let code = u16::from_str_radix(hex, 16).map_err(|_| INVALID)?;
                    if (0xd800..=0xdbff).contains(&code) {
                        if input.get(at + 1..at + 3) != Some(b"\\u") || at + 6 >= input.len() {
                            return Err(INVALID.into());
                        }
                        let low = std::str::from_utf8(&input[at + 3..at + 7])
                            .ok()
                            .and_then(|hex| u16::from_str_radix(hex, 16).ok())
                            .filter(|low| (0xdc00..=0xdfff).contains(low))
                            .ok_or(INVALID)?;
                        let _ = low;
                        at += 6;
                        b'!'
                    } else if (0xdc00..=0xdfff).contains(&code) {
                        return Err(INVALID.into());
                    } else {
                        u8::try_from(code).unwrap_or(b'!')
                    }
                }
                Some(b'"') => b'"',
                Some(b'\\') => b'\\',
                Some(b'/') => b'/',
                Some(b'b') => 8,
                Some(b'f') => 12,
                Some(b'n') => b'\n',
                Some(b'r') => b'\r',
                Some(b't') => b'\t',
                _ => return Err(INVALID.into()),
            }
        };
        output.push(char::from(
            matches!(decoded, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-')
                .then_some(decoded)
                .unwrap_or(b'!'),
        ));
        at += 1;
    }
    output.push('"');
    Ok(())
}

/// Recovery code §3's memory-hard KDF alone: the web loads this module only while making or redeeming a code.
#[cfg(feature = "recovery-kdf")]
pub fn evaluate_recovery_kdf(input: &str) -> String {
    #[derive(Deserialize)]
    struct RecoveryKdfRequest {
        op: String,
        data: String,
    }

    envelope(bounded(input).and_then(|()| {
        let request: RecoveryKdfRequest =
            serde_json::from_str(input).map_err(|_| "invalid_request".to_string())?;
        if request.op != "recovery_derive" {
            return Err("invalid_request".into());
        }
        recovery::derive(&request.data)
    }))
}

fn bounded(input: &str) -> Result<(), String> {
    if input.len() > MAX_REQUEST_BYTES {
        return Err("request_too_large".into());
    }
    Ok(())
}

pub(crate) fn envelope(result: Result<Value, String>) -> String {
    match result {
        Ok(value) => json!({ "version": 1, "ok": value }).to_string(),
        Err(error) => json!({ "version": 1, "error": error }).to_string(),
    }
}

/// A request, `{"op": "<variant>", <its fields>...}`, as `T`'s variant: `op` is read first, skipping the rest, and the
/// variant is then read straight from the request, where `op` is a field it ignores.
///
/// Serde's own internal tagging (`tag = "op"`) buffers the request into an intermediate tree before it reads the
/// variant from that. It held every request twice, and the web module carried every field type's deserializer twice.
fn tagged<'de, T: Deserialize<'de>>(input: &'de str) -> Result<T, serde_json::Error> {
    #[derive(Deserialize)]
    struct Op<'a> {
        #[serde(borrow)]
        op: std::borrow::Cow<'a, str>,
    }
    let op = serde_json::from_str::<Op>(input)?.op;
    T::deserialize(Tagged { op: &op, input })
}

struct Tagged<'a, 'de> {
    op: &'a str,
    input: &'de str,
}

impl<'de> serde::Deserializer<'de> for Tagged<'_, 'de> {
    type Error = serde_json::Error;

    fn deserialize_any<V: serde::de::Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
        Err(serde::de::Error::custom("a request is read as an enum"))
    }

    fn deserialize_enum<V: serde::de::Visitor<'de>>(
        self,
        _: &'static str,
        _: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        visitor.visit_enum(self)
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf option unit
        unit_struct newtype_struct seq tuple tuple_struct map struct identifier ignored_any
    }
}

impl<'de> serde::de::EnumAccess<'de> for Tagged<'_, 'de> {
    type Error = serde_json::Error;
    type Variant = Self;

    fn variant_seed<S: serde::de::DeserializeSeed<'de>>(
        self,
        seed: S,
    ) -> Result<(S::Value, Self), Self::Error> {
        let op = serde::de::value::StrDeserializer::<serde_json::Error>::new(self.op);
        Ok((seed.deserialize(op)?, self))
    }
}

impl<'de> serde::de::VariantAccess<'de> for Tagged<'_, 'de> {
    type Error = serde_json::Error;

    fn unit_variant(self) -> Result<(), Self::Error> {
        Err(serde::de::Error::custom("every op has fields"))
    }

    fn newtype_variant_seed<S: serde::de::DeserializeSeed<'de>>(
        self,
        seed: S,
    ) -> Result<S::Value, Self::Error> {
        self.body(|request| seed.deserialize(request))
    }

    fn tuple_variant<V: serde::de::Visitor<'de>>(
        self,
        _: usize,
        _: V,
    ) -> Result<V::Value, Self::Error> {
        Err(serde::de::Error::custom("every op has named fields"))
    }

    fn struct_variant<V: serde::de::Visitor<'de>>(
        self,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.body(|request| serde::Deserializer::deserialize_struct(request, "", fields, visitor))
    }
}

impl<'de> Tagged<'_, 'de> {
    /// The variant's fields from the request itself. Only an object: an internally tagged enum also took
    /// `["<op>", <fields in order>...]`, which no client sends.
    fn body<T>(
        self,
        read: impl FnOnce(
            &mut serde_json::Deserializer<serde_json::de::StrRead<'de>>,
        ) -> Result<T, serde_json::Error>,
    ) -> Result<T, serde_json::Error> {
        let json = self.input.trim_start_matches([' ', '\t', '\n', '\r']);
        if !json.starts_with('{') {
            return Err(serde::de::Error::custom("a request is an object"));
        }
        let mut request = serde_json::Deserializer::from_str(self.input);
        let value = read(&mut request)?;
        request.end()?;
        Ok(value)
    }
}

fn run_assistant(request: AssistantRequest) -> Result<Value, String> {
    match request {
        AssistantRequest::AssistantKeygenDropbox { random } => assistant::keygen_dropbox(&random),
        AssistantRequest::AssistantDropbox { assistant } => assistant::dropbox(assistant.as_ref()),
        AssistantRequest::AssistantKeygenGrant {
            random,
            client,
            ops,
            cap,
            now,
        } => assistant::keygen_grant(&random, &client, &ops, cap, now),
        AssistantRequest::AssistantRevoke { grant, value, now } => {
            assistant::revoke(&grant, &value, now)
        }
        AssistantRequest::AssistantRenew { grant, value, now } => {
            assistant::renew(&grant, &value, now)
        }
        AssistantRequest::AssistantGrants {
            grants,
            read,
            play,
            local_revoked,
            now,
        } => assistant::list(
            grants.as_ref(),
            read.as_ref(),
            play.as_ref(),
            &local_revoked,
            now,
        ),
        AssistantRequest::AssistantKeygenPlay { grant, client, now } => {
            assistant::keygen_play(&grant, &client, now)
        }
        AssistantRequest::AssistantGrantKey { random } => assistant::grant_key(&random),
        AssistantRequest::AssistantKeygenRead {
            grant,
            random,
            client,
            now,
        } => assistant::keygen_read(&grant, &random, &client, now),
        AssistantRequest::AssistantOpen {
            library,
            device,
            sealed,
            assistant,
            grants,
            applied,
            local_revoked,
            local_applied,
            play,
            queue,
            awake_since,
            now,
        } => assistant::open(
            &sealed,
            &assistant::Library {
                library: &library,
                device: &device,
                dropbox: assistant.as_ref(),
                grants: grants.as_ref(),
                applied: applied.as_ref(),
                local_revoked: &local_revoked,
                local_applied: &local_applied,
                play: play.as_ref(),
                queue: match queue.as_deref() {
                    None | Some("library") => den_assistant::Queue::Library,
                    Some("tv") => den_assistant::Queue::Tv,
                    Some(_) => return Err("invalid_queue".into()),
                },
                awake_since,
            },
            now,
        ),
        AssistantRequest::AssistantPrune {
            applied,
            local_applied,
            now,
        } => assistant::prune(applied.as_ref(), &local_applied, now),
        AssistantRequest::PlaybackReceiptOpen {
            library,
            device,
            sealed,
            assistant,
            applied,
            local_applied,
            now,
        } => assistant::playback_receipt_open(
            &sealed,
            &library,
            &device,
            assistant.as_ref(),
            applied.as_ref(),
            &local_applied,
            now,
        ),
    }
}

/// The compact receipt dispatcher keeps one duplicate-rejecting parse and one set of generic field readers instead
/// of generating five serde enum visitors. That matters in the lazy WASM module and also makes unknown fields fail.
fn run_playback_receipts_v2(input: &str) -> Result<Value, String> {
    const INVALID: &str = "invalid_request";
    if !den_assistant::playback_receipt_v2_exact_integer_spellings(input.as_bytes()) {
        return Err(INVALID.into());
    }
    #[cfg(test)]
    web_core::record_request_fields_parse();
    let mut fields = serde_json::from_str::<serde_json::Map<String, Value>>(input)
        .map_err(|_| INVALID.to_string())?;
    // Protect every encoded secret immediately after the one allocating parse. This precedes even `op` and `role`
    // validation, so every later early return drops a wiping owner rather than serde_json's ordinary String.
    let mut sensitive = SensitiveReceiptFields::protect(&mut fields);
    let op: String = web_core::take(&mut fields, "op")?;
    let answer = match op.as_str() {
        "playback_receipt_v2_authority" => {
            let random = sensitive.optional(&mut fields, "random")?;
            let role: String = web_core::take(&mut fields, "role")?;
            assistant::playback_receipt_v2_authority(&role, random.as_deref().map(String::as_str))
        }
        "playback_receipt_v2_proof" => {
            let authority = sensitive.required(&mut fields, "authority")?;
            assistant::playback_receipt_v2_proof(
                &authority,
                &web_core::value(&mut fields, "operation")?,
            )
        }
        "playback_receipt_v2_keygen" => {
            let random = sensitive.required(&mut fields, "random")?;
            assistant::playback_receipt_v2_keygen(&random)
        }
        "playback_receipt_v2_drain" => assistant::playback_receipt_v2_drain(
            &web_core::text(&mut fields, "response")?,
            &web_core::text(&mut fields, "household")?,
            &web_core::text(&mut fields, "route")?,
            &web_core::text(&mut fields, "binding")?,
        ),
        "playback_receipt_v2_open" => {
            let secret = sensitive.required(&mut fields, "secret")?;
            assistant::playback_receipt_v2_open(
                &web_core::text(&mut fields, "sealed")?,
                &secret,
                &web_core::text(&mut fields, "household")?,
                &web_core::text(&mut fields, "route")?,
                &web_core::text(&mut fields, "binding")?,
                web_core::take(&mut fields, "generation")?,
                &web_core::text(&mut fields, "kid")?,
                &web_core::text(&mut fields, "id")?,
                &web_core::default_vector(&mut fields, "applied")?,
                &web_core::text(&mut fields, "device")?,
                web_core::take(&mut fields, "now")?,
            )
        }
        _ => return Err(INVALID.into()),
    };
    if fields.is_empty() {
        answer
    } else {
        Err(INVALID.into())
    }
}

/// Allocations moved out of serde_json's tree before any request field can fail. Their empty String placeholders
/// preserve unknown-field rejection, while these owners wipe the original allocations on every return path.
#[derive(Default)]
struct SensitiveReceiptFields {
    authority: Option<zeroize::Zeroizing<String>>,
    random: Option<zeroize::Zeroizing<String>>,
    secret: Option<zeroize::Zeroizing<String>>,
}

impl SensitiveReceiptFields {
    fn protect(fields: &mut serde_json::Map<String, Value>) -> Self {
        let take = |fields: &mut serde_json::Map<String, Value>, name| match fields.get_mut(name) {
            Some(Value::String(text)) => Some(zeroize::Zeroizing::new(std::mem::take(text))),
            _ => None,
        };
        Self {
            authority: take(fields, "authority"),
            random: take(fields, "random"),
            secret: take(fields, "secret"),
        }
    }

    fn slot(&mut self, name: &str) -> &mut Option<zeroize::Zeroizing<String>> {
        match name {
            "authority" => &mut self.authority,
            "random" => &mut self.random,
            "secret" => &mut self.secret,
            _ => unreachable!("only receipt secrets use the sensitive reader"),
        }
    }

    fn required(
        &mut self,
        fields: &mut serde_json::Map<String, Value>,
        name: &str,
    ) -> Result<zeroize::Zeroizing<String>, String> {
        match self.slot(name).take() {
            Some(text) => {
                web_core::text(fields, name)?;
                Ok(text)
            }
            None => web_core::text(fields, name).map(zeroize::Zeroizing::new),
        }
    }

    fn optional(
        &mut self,
        fields: &mut serde_json::Map<String, Value>,
        name: &str,
    ) -> Result<Option<zeroize::Zeroizing<String>>, String> {
        match self.slot(name).take() {
            Some(text) => {
                web_core::text(fields, name)?;
                Ok(Some(text))
            }
            None => web_core::optional::<String>(fields, name)
                .map(|text| text.map(zeroize::Zeroizing::new)),
        }
    }
}

#[cfg(test)]
fn run(request: Request) -> Result<Value, String> {
    match request {
        Request::Name { row } => Ok(json!(wire::name(&row)?)),
        Request::Newest { row } => Ok(json!(wire::newest(&row)?)),
        Request::Merge { a, b } => merge(&a, &b),
        Request::Capture {
            before,
            after,
            at,
            id,
        } => capture(&before, &after, &at, &id),
        #[cfg(feature = "tracker-delivery")]
        Request::Commands { event, current } => commands(&event, &current),
        Request::EpisodeMark {
            row,
            mark,
            authoritative,
        } => episode_mark(&row, &mark, authoritative),
        Request::AiredEpisodes {
            seasons,
            last_aired,
        } => Ok(aired_episodes(&seasons, last_aired)),
        Request::SeriesState {
            seasons,
            last_aired,
            watched,
        } => Ok(series_state(&seasons, last_aired, &watched)),
        Request::EpisodeAfter {
            seasons,
            last_aired,
            at,
        } => Ok(episode_after(at, &seasons, last_aired)),
        Request::ContinueTarget {
            seasons,
            last_aired,
            last_played,
        } => Ok(continue_target(&seasons, last_aired, last_played)),
        Request::ContinueEntry(input) => Ok(continue_entry(&input)),
        #[cfg(feature = "library-columns")]
        Request::ContinueRow(input) => continue_row(input),
        Request::NewEpisodes(input) => new_episodes(&input),
        Request::Issue {
            last,
            seen,
            now,
            device,
        } => {
            let last = seen.map(|seen| last.clone().max(seen)).unwrap_or(last);
            Ok(json!(last.issue(now, device)?))
        }
        #[cfg(feature = "tracker-delivery")]
        Request::Decide { command, remote } => Ok(json!(decide(&command, &remote))),
        Request::EpisodeStateV4 {
            title,
            season,
            episode,
            now,
        } => {
            let title = title.as_ref().map(library_v4::readable).transpose()?;
            let season = season.as_ref().map(library_v4::readable).transpose()?;
            let episode = match &episode {
                Value::String(key) => key.clone(),
                other => other.to_string(),
            };
            library_v4::state::episode_state(title.as_ref(), season.as_ref(), &episode, now)
        }
        Request::SeasonStateV4 { title, season, now } => {
            let title = title.as_ref().map(library_v4::readable).transpose()?;
            let season = season.as_ref().map(library_v4::readable).transpose()?;
            library_v4::state::season_state(title.as_ref(), season.as_ref(), now)
        }
        Request::FilmStateV4 { title, now } => {
            library_v4::state::film_state(&library_v4::readable(&title)?, now)
        }
        #[cfg(feature = "tracker-delivery")]
        Request::SettleV4 {
            outcome,
            built_from,
            order,
            entry,
        } => library_v4::delivery::settle(
            &outcome,
            &built_from,
            &order,
            entry.as_ref().filter(|e| !e.is_null()),
        ),
        Request::Lease { input } => lease(&input),
        Request::WriteBackV4 {
            documents,
            kept,
            log,
            now,
        } => library_v4::write_back(&documents, &kept, &log, now),
        Request::DocDecode { plaintext, name } => Ok(library_v4::decode(
            &library_v4::codec::unbase64(&plaintext)?,
            name.as_deref(),
        )),
        Request::DocEncode { document, write } => library_v4::encode(&document, write),
        Request::DocName { document } => Ok(json!(library_v4::name(&document)?)),
        Request::CompactionGuard { unreadable, rows } => {
            Ok(library_v4::compaction_guard(unreadable, rows))
        }
        Request::DocMerge { a, b } => library_v4::doc_merge(&a, &b),
        Request::ProfilesValidate { document, stored } => {
            profiles::validate_input(&document, stored)
        }
        #[cfg(feature = "profile-admin")]
        Request::ProfilesMerge { a, b } => profiles::merge(&a, &b),
        Request::ProfilesApply {
            document,
            operation,
            profile,
            entry,
            value,
            at,
        } => profiles::apply(
            &document,
            &operation,
            &profile,
            entry.as_ref(),
            value.as_ref(),
            at.as_ref(),
        ),
        #[cfg(feature = "profile-admin")]
        Request::ProfilesMaterialize { document } => profiles::materialize(&document),
        #[cfg(feature = "profile-admin")]
        Request::ProfilesCreateNext { input } => profiles::create_next(&input),

        Request::ProfilesConstructDirectory { input } => profiles::construct_directory(&input),
        Request::ProfilesSnapshotDigest { kind, input } => profiles::snapshot_digest(&kind, &input),

        Request::ProfilesResetNext { input } => profiles::reset_next(&input),
        Request::ProfilesPartitionPreferences { values } => {
            profiles::partition_preferences(&values)
        }
        Request::ProfilesSeedPreferences { input } => profiles::seed_preferences(&input),
        Request::PreferencesSubtitleV1 {
            operation,
            values,
            choice,
        } => preferences::subtitle_v1(&operation, values.as_ref(), choice.as_ref()),
        Request::PreferencesInterfaceLanguageV1 {
            operation,
            values,
            language,
        } => preferences::interface_language_v1(&operation, values.as_ref(), language.as_deref()),
        Request::HeadingV1 { heading } => headings::normalize_v1(&heading),
        Request::ProfileHouseholdWrite { row } => profiles::household_write(&row),
        Request::ProfileHouseholdAudit { rows } => profiles::household_audit(&rows),
        Request::ProfilePolicyNormalizeLegacy { legacy } => {
            profiles::normalize_legacy(legacy.as_deref())
        }
        Request::ProfilePolicyAllows {
            policy,
            minimum_age,
            explicit_approval,
        } => profiles::policy_allows(&policy, minimum_age.as_ref(), explicit_approval),
        Request::ProfilePolicyRelation { a, b } => profiles::policy_relation(&a, &b),
        Request::KidTitleApprovalsValidate {
            logical_name,
            document,
            directory,
        } => profiles::approvals_validate(&logical_name, &document, &directory),
        Request::KidTitleApprovalsMerge {
            logical_name,
            a,
            b,
            directory,
        } => profiles::approvals_merge(&logical_name, &a, &b, &directory),
        Request::TitleState { title, now } => Ok(library_v4::state::title_state(
            &library_v4::readable(&title)?,
            now,
        )),
        #[cfg(feature = "library-columns")]
        Request::LibraryColumns {
            documents,
            queries,
            now,
            layouts,
            airing,
        } => {
            library_v4::columns::answer(documents, &queries, now, layouts.as_ref(), airing.as_ref())
        }
        Request::ApplyWrite {
            write,
            target,
            title,
            seasons,
            receipts,
            now,
        } => library_v4::write::apply_write(
            &write,
            &target,
            title.as_ref(),
            &seasons,
            &receipts,
            now,
        ),
        #[cfg(feature = "tracker-delivery")]
        Request::DeliveryWrite {
            document,
            identity,
            commands,
        } => library_v4::delivery::delivery_write(document.as_ref(), &identity, &commands),
        Request::DownloadMerge { a, b } => download_merge(&a, &b),
        Request::DownloadStatus {
            row,
            answer,
            clock,
            now,
        } => download_status(&row, answer.as_ref(), clock.as_ref(), now),
        Request::DownloadNext {
            row,
            releases,
            resolution,
            complete,
        } => download_next(&row, &releases, &resolution, complete),
        Request::DownloadRetry { row, now } => download_retry(&row, now),
        Request::DownloadCancelSafe {
            row,
            rows,
            identity,
        } => download_cancel_safe(&row, &rows, identity.as_deref()),
        Request::DownloadEscalate {
            releases,
            original,
            preferred,
            tried,
            in_flight,
            stage,
            stage_at,
            started_at,
            capped_at,
            now,
        } => download_escalate(
            &releases,
            original.as_deref(),
            preferred.as_deref(),
            &tried,
            &in_flight,
            &RaceState {
                stage,
                stage_at,
                started_at,
                capped_at,
            },
            now,
        ),
        Request::DownloadPrune {
            rows,
            states,
            watched,
            now,
        } => download_prune(&rows, &states, &watched, now),
        Request::RankReleases {
            releases,
            original,
            preferred,
            tried,
        } => Ok(rank_releases(
            &releases,
            original.as_deref(),
            preferred.as_deref(),
            &tried,
        )),
        #[cfg(feature = "audio-pick")]
        Request::AudioPick {
            tracks,
            kept,
            wanted,
        } => Ok(audio::answer(&tracks, kept.as_deref(), &wanted)),
        Request::WatchName {
            media,
            id,
            season,
            episode,
        } => Ok(json!(watch_row_name(&media, id, season, episode)?)),
        Request::ReceiptName {
            provider,
            account,
            target,
        } => Ok(json!(receipt_row_name(&provider, &account, &target)?)),
        Request::RecoveryCode { random } => recovery::code(&random),
        Request::RecoveryRead { text } => recovery::read(&text),
        #[cfg(feature = "recovery-kdf")]
        Request::RecoveryDerive { data } => recovery::derive(&data),
        Request::Retry {
            attempts,
            now,
            retry_after,
        } => {
            // Same capped exponential delay as the outbox, with provider Retry-After as a lower bound.
            let delay = (5_000u64 * (1u64 << attempts.min(10))).min(1_800_000);
            let at = now
                .checked_add(delay)
                .ok_or("time_overflow")?
                .max(retry_after.unwrap_or(0));
            if at > wire::MAX_SAFE_INTEGER {
                return Err("time_overflow".into());
            }
            Ok(json!(at))
        }
        Request::SourceOutcome(input) => source_outcome(&input),
        Request::SourceWait(input) => source_wait(&input),
        Request::SubtitlePick(input) => subtitle_pick(&input),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        evaluate, evaluate_assistant, evaluate_core, evaluate_deferred, evaluate_legacy,
        evaluate_startup, playback_receipt_v2_input, web_core, ReceiptV2Input,
        SensitiveReceiptFields,
    };
    use serde_json::{json, Value};
    use zeroize::Zeroize;

    #[test]
    fn a_request_is_an_object_naming_its_op_anywhere() {
        let answer = |request: &str| -> Value { serde_json::from_str(&evaluate(request)).unwrap() };
        let guard = json!({"version": 1, "ok": {"compact": true}});
        for request in [
            r#"{"op":"compaction_guard","unreadable":1,"rows":2}"#,
            r#"{"unreadable":1,"rows":2,"op":"compaction_guard"}"#,
            " \n{\"rows\":2,\"op\":\"compaction_guard\",\"future\":[{}],\"unreadable\":1}\t",
        ] {
            assert_eq!(answer(request), guard, "{request}");
            assert_eq!(evaluate(request), evaluate_legacy(request), "{request}");
        }
        let refused = json!({"version": 1, "error": "invalid_request"});
        for request in [
            // Serde's internally tagged enums read an array as the op and then its fields in order.
            r#"["compaction_guard",1,2]"#,
            r#"{"op":"compaction_guard","op":"compaction_guard","unreadable":1,"rows":2}"#,
            r#"{"op":"compaction_guard","unreadable":1,"rows":2,"rows":2}"#,
            r#"{"op":"compaction_guard","unreadable":1,"rows":2} {}"#,
            r#"{"op":1,"unreadable":1,"rows":2}"#,
            r#"{"unreadable":1,"rows":2}"#,
            r#"{"op":"compaction_guard","unreadable":1}"#,
            r#"{"op":"no_such_op"}"#,
            "{}",
            "",
        ] {
            assert_eq!(answer(request), refused, "{request}");
            assert_eq!(evaluate(request), evaluate_legacy(request), "{request}");
        }
        assert_eq!(
            evaluate_core(r#"{"op":"assistant_prune","now":1}"#),
            json!({"version": 1, "error": "assistant_module"}).to_string()
        );
    }

    #[test]
    fn compact_boundary_matches_the_typed_boundary() {
        for fixture in [
            include_str!("../tests/fixtures/policy-v1.json"),
            include_str!("../tests/fixtures/policy-v4.json"),
            include_str!("../tests/fixtures/profiles-v1.json"),
            include_str!("../tests/fixtures/preferences-v1.json"),
        ] {
            let fixture: Value = serde_json::from_str(fixture).unwrap();
            if let Some(cases) = fixture["cases"].as_array() {
                for case in cases {
                    let request = case["request"].to_string();
                    assert_eq!(
                        evaluate(&request),
                        evaluate_legacy(&request),
                        "{}",
                        case["name"]
                    );
                }
                continue;
            }
            for case in fixture["readCases"].as_array().unwrap() {
                let request = json!({"op":"preferences_subtitle_v1","operation":"read","values":case["values"]}).to_string();
                assert_eq!(
                    evaluate(&request),
                    evaluate_legacy(&request),
                    "{}",
                    case["name"]
                );
            }
            for case in fixture["writeCases"].as_array().unwrap() {
                let request = json!({"op":"preferences_subtitle_v1","operation":"write","choice":case["choice"]}).to_string();
                assert_eq!(
                    evaluate(&request),
                    evaluate_legacy(&request),
                    "{}",
                    case["name"]
                );
            }
            if let Some(cases) = fixture["interfaceLanguageReadCases"].as_array() {
                for case in cases {
                    let request = json!({"op":"preferences_interface_language_v1","operation":"read","values":case["values"]}).to_string();
                    assert_eq!(
                        evaluate(&request),
                        evaluate_legacy(&request),
                        "{}",
                        case["name"]
                    );
                }
            }
            if let Some(cases) = fixture["interfaceLanguageWriteCases"].as_array() {
                for case in cases {
                    let request = json!({"op":"preferences_interface_language_v1","operation":"write","language":case["language"]}).to_string();
                    assert_eq!(
                        evaluate(&request),
                        evaluate_legacy(&request),
                        "{}",
                        case["name"]
                    );
                }
            }
        }
    }

    #[test]
    fn receipt_v2_parser_strings_move_into_wiping_owners() {
        let mut fields = serde_json::from_str::<web_core::RequestFields>(
            r#"{"authority":"encoded-authority","random":"encoded-seed","secret":"encoded-secret"}"#,
        )
        .unwrap()
        .0;
        let mut sensitive = SensitiveReceiptFields::protect(&mut fields);
        assert!(fields.values().all(|value| value == ""));
        let mut authority = sensitive.required(&mut fields, "authority").unwrap();
        let mut random = sensitive.optional(&mut fields, "random").unwrap().unwrap();
        let mut secret = sensitive.required(&mut fields, "secret").unwrap();
        assert!(fields.is_empty());

        authority.zeroize();
        random.zeroize();
        secret.zeroize();
        assert!(authority.is_empty());
        assert!(random.is_empty());
        assert!(secret.is_empty());
    }

    #[test]
    fn receipt_v2_entry_points_never_preparse_sensitive_values() {
        let invalid = json!({"version": 1, "error": "invalid_request"}).to_string();
        for request in [
            r#"{"op":"playback_receipt_v2_authority","random":"encoded-seed"}"#,
            r#"{"op":"playback_receipt_v2_authority","random":"encoded-s\u0065ed"}"#,
            r#"{"op":"playback_receipt_v2_proof","authority":"encoded-authority"}"#,
            r#"{"op":"playback_receipt_v2_proof","authority":"encoded-auth\u006frity"}"#,
            r#"{"op":"playback_receipt_v2_open","secret":"encoded-secret"}"#,
            r#"{"op":"playback_receipt_v2_open","secret":"encoded-s\u0065cret"}"#,
        ] {
            web_core::reset_request_fields_parses();
            assert_eq!(evaluate(request), invalid, "{request}");
            assert_eq!(web_core::request_fields_parses(), 1, "native: {request}");

            web_core::reset_request_fields_parses();
            assert_eq!(evaluate_assistant(request), invalid, "{request}");
            assert_eq!(web_core::request_fields_parses(), 1, "assistant: {request}");

            for (name, call) in [
                ("core", evaluate_core as fn(&str) -> String),
                ("startup", evaluate_startup),
                ("deferred", evaluate_deferred),
            ] {
                web_core::reset_request_fields_parses();
                assert_eq!(
                    call(request),
                    json!({"version": 1, "error": "assistant_module"}).to_string(),
                    "{name}: {request}"
                );
                assert_eq!(web_core::request_fields_parses(), 0, "{name}: {request}");
            }
        }
    }

    #[test]
    fn receipt_v2_escaped_secrets_start_with_a_wiping_request_owner() {
        let request = r#"{"op":"playback_receipt_v2_open","secret":"encoded-s\u0065cret"}"#;
        let Some(ReceiptV2Input::Wiping(mut protected)) =
            playback_receipt_v2_input(request).unwrap()
        else {
            panic!("an escaped receipt secret must create a wiping request owner");
        };
        assert!(protected.contains(r#""secret":"encoded-secret""#));
        protected.zeroize();
        assert!(protected.is_empty());
    }

    #[test]
    fn receipt_v2_valid_escaped_secrets_and_op_keep_native_lazy_parity() {
        let random = "42".repeat(32);
        let plain = format!(r#"{{"op":"playback_receipt_v2_keygen","random":"{random}"}}"#);
        let escaped_secret = format!(
            r#"{{"op":"playback_receipt_v2_keygen","random":"\u0034{}"}}"#,
            &random[1..]
        );
        let escaped_op = format!(
            r#"{{"op":"playback_receipt_v2_\u006beygen","random":"\u0034{}"}}"#,
            &random[1..]
        );
        for request in [escaped_secret, escaped_op] {
            assert_eq!(evaluate(&request), evaluate(&plain), "native: {request}");
            assert_eq!(
                evaluate_assistant(&request),
                evaluate_assistant(&plain),
                "assistant: {request}"
            );
            assert_eq!(
                evaluate_core(&request),
                json!({"version": 1, "error": "assistant_module"}).to_string(),
                "core: {request}"
            );
        }
    }

    #[test]
    fn receipt_v2_duplicate_op_keeps_invalid_module_semantics() {
        let request = r#"{"op":"playback_receipt_v2_keygen","op":"name","random":"\u0034"}"#;
        let invalid = json!({"version": 1, "error": "invalid_request"}).to_string();
        assert_eq!(evaluate(request), invalid);
        assert_eq!(evaluate_assistant(request), invalid);
        assert_eq!(evaluate_core(request), invalid);
    }

    #[test]
    fn malformed_receipt_dispatch_keeps_existing_errors() {
        let invalid = json!({"version": 1, "error": "invalid_request"}).to_string();
        for request in [
            r#"{"random":"encoded-seed"}"#,
            r#"{"op":17,"random":"encoded-seed"}"#,
            r#"{"op":"playback_receipt_v2_authority","random":"encoded-seed"}"#,
            r#"{"op":"playback_receipt_v2_authority","random":"encoded-seed","role":null}"#,
            r#"{"op":"playback_receipt_v2_authority","random":"encoded-seed","role":{}}"#,
        ] {
            assert_eq!(evaluate(request), invalid, "native: {request}");
            assert_eq!(evaluate_assistant(request), invalid, "assistant: {request}");
        }
    }

    #[test]
    fn whole_library_operations_are_not_limited_to_one_megabyte() {
        // serde ignores the framing field, just as the boundary ignores future request fields. This
        // pins the transport limit without making the policy test construct thousands of real rows.
        let request = json!({
            "op": "compaction_guard",
            "unreadable": 0,
            "rows": 1,
            "framing": "x".repeat(2 * 1024 * 1024),
        });
        let response: Value = serde_json::from_str(&evaluate(&request.to_string())).unwrap();
        assert!(response.get("ok").is_some(), "{response}");
    }

    #[cfg(not(feature = "tracker-delivery"))]
    #[test]
    fn tracker_delivery_ops_compile_out() {
        let invalid = json!({"version": 1, "error": "invalid_request"}).to_string();
        for request in [
            r#"{"op":"commands","event":{},"current":{}}"#,
            r#"{"op":"decide","command":{},"remote":{}}"#,
            r#"{"op":"delivery_write","commands":[],"identity":{}}"#,
            r#"{"op":"pending_targets_v4","documents":[],"deliver":{},"now":0}"#,
            r#"{"op":"settle_v4","outcome":{},"built_from":{},"order":{}}"#,
        ] {
            assert_eq!(evaluate_core(request), invalid, "{request}");
        }
        assert_ne!(
            evaluate_core(r#"{"op":"rank_releases","releases":[],"tried":[]}"#),
            invalid
        );
    }

    #[cfg(not(feature = "profile-admin"))]
    #[test]
    fn profile_admin_ops_compile_out_but_viewer_policy_stays() {
        let invalid = json!({"version": 1, "error": "invalid_request"}).to_string();
        for request in [
            r#"{"op":"profiles_merge","a":{},"b":{}}"#,
            r#"{"op":"profiles_materialize","document":{}}"#,
            r#"{"op":"profiles_create_next","input":{}}"#,
            r#"{"op":"profiles_reset_next","input":{}}"#,
        ] {
            assert_eq!(evaluate_core(request), invalid, "{request}");
        }
        assert_ne!(
            evaluate_core(r#"{"op":"profile_policy_allows","policy":{"unrestricted":true}}"#),
            invalid
        );
    }
}
