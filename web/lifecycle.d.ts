export const STARTUP_OPERATIONS: readonly [
  'merge',
  'doc_decode',
  'doc_name',
  'doc_merge',
  'capture',
  'issue',
  'episode_mark',
  'continue_entry',
  'continue_entries',
  'episode_state_v4',
  'profiles_validate',
  'profiles_seed_preferences',
  'preferences_subtitle_v1',
  'preferences_interface_language_v1',
  'profile_policy_allows',
  'kid_title_approvals_validate',
  'title_state',
  'download_status',
];

export function isStartupOperation(op: string): boolean;
