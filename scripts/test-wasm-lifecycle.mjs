import assert from 'node:assert/strict';
import { readFileSync, statSync } from 'node:fs';
import { gzipSync } from 'node:zlib';
import { evaluateStartup, initializeStartup } from '../web/startup.js';
import { evaluateDeferred, initializeDeferred } from '../web/deferred.js';
import { STARTUP_OPERATIONS, isStartupOperation } from '../web/lifecycle.js';

// Everything traced through a true uncached Home render and its immediate subscriptions: decode/merge incoming rows,
// validate controls, project Home, restore events, and answer download state without loading later policy.
const STARTUP_OPS = new Set(STARTUP_OPERATIONS);
// Stamp issuance is synchronous in shared Clock callers that can run before an awaited command boundary. Keep it in
// deferred too, where writes use it directly, rather than forcing every caller to know which module is active.
const SHARED_OPS = new Set(['issue']);
// Native-only Apple operations and Hearth-only provider/download policy are absent from both browser modules.
const CLIENT_UNAVAILABLE = new Set(['audio_pick', 'aired_episodes', 'series_state', 'commands', 'retry',
  'profile_household_audit', 'profile_policy_normalize_legacy', 'download_merge', 'download_status',
  'download_next', 'download_retry', 'download_cancel_safe', 'download_escalate', 'download_prune',
  'rank_releases']);
assert.equal(STARTUP_OPS.size, STARTUP_OPERATIONS.length, 'startup operation manifest has no duplicates');
for (const op of STARTUP_OPERATIONS) assert.equal(isStartupOperation(op), true);
assert.equal(isStartupOperation('apply_write'), false);

await initializeStartup(readFileSync(new URL('../web/generated/den_core_startup_bg.wasm', import.meta.url)));
await initializeDeferred(readFileSync(new URL('../web/generated/den_core_deferred_bg.wasm', import.meta.url)));

const fixtures = ['policy-v1.json', 'policy-v4.json', 'profiles-v1.json'].map((name) =>
  JSON.parse(
    readFileSync(new URL(`../crates/den-sync/tests/fixtures/${name}`, import.meta.url)),
  ),
);
const approvalMerge = fixtures
  .flatMap((fixture) => fixture.cases)
  .find((test) => test.request.op === 'kid_title_approvals_merge');
assert.ok(approvalMerge, 'approval merge fixture supplies a valid approval document');
fixtures.push({
  cases: [
    {
      name: 'startup validates a stored Kid approval document',
      request: {
        op: 'kid_title_approvals_validate',
        logicalName: approvalMerge.request.logicalName,
        document: approvalMerge.request.a,
        directory: approvalMerge.request.directory,
      },
      ok: approvalMerge.request.a,
    },
    {
      name: 'startup projects an empty title document',
      request: {
        op: 'title_state',
        title: { format: 4, kind: 'title', title: { type: 'movie', id: 550 } },
        now: 1_000,
      },
      ok: {
        status: null,
        resume: null,
        reaction: null,
        deleted: null,
        dismissed: null,
        episodesReset: null,
        addedAt: null,
        watchedAt: null,
      },
    },
    {
      name: 'deferred reaches profile materialization validation',
      request: { op: 'profiles_materialize', document: {} },
      error: 'profiles_migration_required',
    },
  ],
});
// The stored subtitle choice and page language decide the first frame: read in startup, before deferred policy.
const preferences = JSON.parse(
  readFileSync(new URL('../crates/den-sync/tests/fixtures/preferences-v1.json', import.meta.url)),
);
fixtures.push({
  cases: [
    ...preferences.readCases.map(({ name, values, choice }) => ({
      name,
      request: { op: 'preferences_subtitle_v1', operation: 'read', values },
      ok: { version: 1, choice },
    })),
    ...preferences.writeCases.map(({ name, choice, changes }) => ({
      name,
      request: { op: 'preferences_subtitle_v1', operation: 'write', choice },
      ok: { version: 1, changes },
    })),
    ...preferences.interfaceLanguageReadCases.map(({ name, values, selection }) => ({
      name,
      request: { op: 'preferences_interface_language_v1', operation: 'read', values },
      ok: { version: 1, selection },
    })),
    ...preferences.interfaceLanguageWriteCases.map(({ name, language, changes }) => ({
      name,
      request: { op: 'preferences_interface_language_v1', operation: 'write', language },
      ok: { version: 1, changes },
    })),
  ],
});
let count = 0;
let startupCount = 0;
let deferredCount = 0;
const coveredStartup = new Set();
for (const fixture of fixtures) {
  for (const test of fixture.cases) {
    if (test.request.op.startsWith('assistant_') || test.request.op === 'recovery_derive') continue;
    // Native or Hearth only: neither lifecycle module carries them.
    if (CLIENT_UNAVAILABLE.has(test.request.op)) {
      for (const own of [evaluateStartup, evaluateDeferred]) {
        assert.equal(JSON.parse(own(JSON.stringify(test.request))).error, 'invalid_request', test.name);
      }
      continue;
    }
    const startup = STARTUP_OPS.has(test.request.op);
    const request = JSON.stringify(test.request);
    const result = JSON.parse((startup ? evaluateStartup : evaluateDeferred)(request));
    assert.deepEqual(
      result,
      'error' in test ? { version: 1, error: test.error } : { version: 1, ok: test.ok },
      test.name,
    );
    const opposite = JSON.parse((startup ? evaluateDeferred : evaluateStartup)(request));
    if (SHARED_OPS.has(test.request.op))
      assert.deepEqual(
        opposite,
        result,
        `${test.name}: shared operation agrees in both lifecycle modules`,
      );
    else
      assert.equal(
        opposite.error,
        'invalid_request',
        `${test.name}: opposite module refuses ${test.request.op}`,
      );
    count++;
    if (startup) {
      startupCount++;
      coveredStartup.add(test.request.op);
    }
    else deferredCount++;
  }
}

assert.deepEqual(
  [...coveredStartup].sort(),
  [...STARTUP_OPS].sort(),
  'every startup operation has a real-Wasm contract case',
);

console.log(
  `PASS: ${count} lifecycle contract cases (${startupCount} startup, ${deferredCount} deferred)`,
);
// The startup module holds `LibraryColumns` (~97 KB of it): the library read once and Home, Continue Watching,
// History, the watchlist and the newest stamp answered in one call each, in place of a policy call per document.
const budgets = new Map([
  // `new_episodes` (Home's Coming up and new episodes, asked in the content Worker, which loads only startup): 8.5 KB.
  ['den_core_startup', 510_000],
  ['den_core_deferred', 732_000],
]);
let combined = 0;
for (const [module, budget] of budgets) {
  const file = new URL(`../web/generated/${module}_bg.wasm`, import.meta.url);
  const bytes = statSync(file).size;
  combined += bytes;
  assert.ok(bytes <= budget, `${module}_bg.wasm is ${bytes} bytes (budget ${budget})`);
  const gzip = gzipSync(readFileSync(file), { level: 9 }).byteLength;
  console.log(`PASS: ${module}_bg.wasm ${bytes} raw, ${gzip} gzip (budget ${budget})`);
}
// `subtitle_pick` (the player's automatic subtitle, in deferred) added 8 KB.
assert.ok(combined <= 1_242_000, `lifecycle modules total ${combined} bytes (budget 1242000)`);
console.log(`PASS: lifecycle modules total ${combined} raw (budget 1242000)`);
