// Repository rules and merge requests — mirrors `src/server/project_api.rs`
// and `src/project/{rules,mr,service,diff}.rs`.
import { getClient } from './client';
import type { Blob } from './files';

export type Role = 'developer' | 'maintainer' | 'owner';

export interface Allowed {
  /** `null` is "no one". */
  role: Role | null;
  users: string[];
  teams: string[];
}

export interface ProtectedBranch {
  pattern: string;
  push: Allowed;
  merge: Allowed;
  allow_force_push: boolean;
  code_owner_approval: boolean;
}

export interface ProtectedTag {
  pattern: string;
  create: Allowed;
}

export interface PushRules {
  commit_message: string;
  commit_message_forbidden: string;
  branch_name: string;
  author_email: string;
  file_name_forbidden: string;
  max_file_size_mb: number;
  deny_delete_tag: boolean;
  prevent_secrets: boolean;
  require_dco: boolean;
}

export type MergeMethod = 'merge' | 'semi_linear' | 'fast_forward';
export type SquashOption = 'never' | 'allow' | 'encourage' | 'require';

export interface ApprovalRule {
  name: string;
  required: number;
  users: string[];
  teams: string[];
  branch: string;
}

export interface MergeSettings {
  method: MergeMethod;
  squash: SquashOption;
  remove_source_branch: boolean;
  require_resolved_threads: boolean;
  approval_rules: ApprovalRule[];
  prevent_author_approval: boolean;
  prevent_committer_approval: boolean;
  reset_approvals_on_push: boolean;
}

export interface RepoSettings {
  revision: number;
  protected_branches: ProtectedBranch[];
  protected_tags: ProtectedTag[];
  push_rules: PushRules;
  merge_requests: MergeSettings;
  lfs: { enabled: boolean; max_file_size_mb: number };
}

export type SettingsSection =
  'protected_branches' | 'protected_tags' | 'push_rules' | 'merge_requests' | 'lfs';

export interface Branch {
  name: string;
  sha: string;
  default: boolean;
  protected: boolean;
  can_push: boolean;
}

export type MrState = 'opened' | 'closed' | 'merged';
export type Side = 'old' | 'new';

export interface MrSummary {
  iid: number;
  title: string;
  author: string;
  state: MrState;
  draft: boolean;
  source_branch: string;
  target_branch: string;
  created_at: number;
  updated_at: number;
  approvals: number;
  unresolved: number;
  reviewers: string[];
}

export interface Note {
  id: number;
  author: string;
  body: string;
  created_at: number;
  edited_at: number | null;
  applied: number[];
}

export interface Thread {
  id: number;
  position: { path: string; side: Side; line: number; outdated: boolean } | null;
  resolvable: boolean;
  resolved_by: string | null;
  notes: Note[];
}

export interface MergeCheck {
  name: string;
  ok: boolean;
  detail?: string;
}

export interface ApprovalStatus {
  name: string;
  kind: 'rule' | 'code_owner';
  required: number;
  eligible: string[];
  approved_by: string[];
  satisfied: boolean;
  auto_approved: boolean;
}

export interface MergeRequest {
  iid: number;
  title: string;
  description: string;
  author: string;
  source_branch: string;
  target_branch: string;
  state: MrState;
  draft: boolean;
  squash: boolean | null;
  remove_source_branch: boolean;
  created_at: number;
  updated_at: number;
  head_sha: string;
  target_sha: string;
  reviewers: string[];
  assignees: string[];
  approvals: { user: string; at: number; sha: string }[];
  changes_requested: string[];
  threads: Thread[];
  versions: { base: string; head: string; at: number }[];
  events: { at: number; actor: string; kind: string; detail?: string }[];
  merged: { by: string | null; at: number; sha: string } | null;
  mergeable: boolean;
  checks: MergeCheck[];
  approval_rules: ApprovalStatus[];
  can: { edit: boolean; merge: boolean; approve: boolean; push_to_source: boolean };
  source_exists: boolean;
  commits: number;
  behind: number;
  method: MergeMethod;
  will_squash: boolean;
  merge_message: string;
  squash_message: string;
}

export interface DiffLine {
  kind: string;
  old: number | null;
  new: number | null;
  text: string;
}

export interface FileDiff {
  old_path: string;
  new_path: string;
  status: string;
  additions: number;
  deletions: number;
  binary: boolean;
  truncated: boolean;
  hunks: { header: string; lines: DiffLine[] }[];
  old_blob: Blob | null;
  new_blob: Blob | null;
}

export interface MrCommit {
  sha: string;
  author: string;
  at: number;
  message: string;
}

export interface ConflictRegion {
  ours: string;
  base: string;
  theirs: string;
  scope: string;
  both: string | null;
}

export interface Conflicts {
  head_sha: string;
  target_sha: string;
  files: { path: string; reason: string | null; merged: string; regions: ConflictRegion[] }[];
}

export type RegionChoice =
  { choice: 'ours' | 'theirs' | 'base' | 'both' } | { choice: 'custom'; text: string };

export interface NewThread {
  body: string;
  resolvable?: boolean;
  position?: { path: string; side: Side; line: number; head_sha: string };
}

export interface NewMergeRequest {
  title: string;
  description: string;
  source_branch: string;
  target_branch: string;
  draft: boolean;
  squash?: boolean;
  remove_source_branch?: boolean;
  reviewers: string[];
}

export type MrChanges = Partial<{
  title: string;
  description: string;
  target_branch: string;
  draft: boolean;
  squash: boolean;
  remove_source_branch: boolean;
  reviewers: string[];
  state: 'opened' | 'closed';
}>;

const repo = (name: string) => `/repos/${encodeURIComponent(name)}`;
const mr = (name: string, iid: number) => `${repo(name)}/merge_requests/${iid}`;

async function send<T>(
  method: 'get' | 'post' | 'put' | 'patch' | 'delete',
  url: string,
  data?: unknown,
  params?: Record<string, unknown>,
): Promise<T> {
  const resp = await getClient().request<T>({ method, url, data, params });
  return resp.data;
}

export const getSettings = (name: string) => send<RepoSettings>('get', `${repo(name)}/settings`);

/** Replaces one section. `revision` is the one the form was filled from. */
export const putSettings = (
  name: string,
  section: SettingsSection,
  revision: number,
  value: unknown,
) => send<RepoSettings>('put', `${repo(name)}/settings/${section}`, { revision, value });

export const listBranches = (name: string) => send<Branch[]>('get', `${repo(name)}/branches`);

export const deleteBranch = (name: string, branch: string) =>
  send<null>('delete', `${repo(name)}/branches`, undefined, { branch });

export const listMergeRequests = (name: string, state?: MrState) =>
  send<MrSummary[]>('get', `${repo(name)}/merge_requests`, undefined, state ? { state } : {});

export const createMergeRequest = (name: string, body: NewMergeRequest) =>
  send<MergeRequest>('post', `${repo(name)}/merge_requests`, body);

export const getMergeRequest = (name: string, iid: number) =>
  send<MergeRequest>('get', mr(name, iid));

export const updateMergeRequest = (name: string, iid: number, body: MrChanges) =>
  send<MergeRequest>('patch', mr(name, iid), body);

export const getMrCommits = (name: string, iid: number) =>
  send<MrCommit[]>('get', `${mr(name, iid)}/commits`);

export const getMrDiff = (name: string, iid: number, version?: number) =>
  send<FileDiff[]>(
    'get',
    `${mr(name, iid)}/diff`,
    undefined,
    version === undefined ? {} : { version },
  );

export const addThread = (name: string, iid: number, body: NewThread) =>
  send<MergeRequest>('post', `${mr(name, iid)}/threads`, body);

export const replyToThread = (name: string, iid: number, thread: number, body: string) =>
  send<MergeRequest>('post', `${mr(name, iid)}/threads/${thread}`, { body });

export const resolveThread = (name: string, iid: number, thread: number, resolved: boolean) =>
  send<MergeRequest>('put', `${mr(name, iid)}/threads/${thread}`, { resolved });

export const editNote = (name: string, iid: number, thread: number, note: number, body: string) =>
  send<MergeRequest>('put', `${mr(name, iid)}/threads/${thread}/notes/${note}`, { body });

export const deleteNote = (name: string, iid: number, thread: number, note: number) =>
  send<MergeRequest>('delete', `${mr(name, iid)}/threads/${thread}/notes/${note}`);

export const applySuggestion = (
  name: string,
  iid: number,
  thread: number,
  note: number,
  index: number,
) =>
  send<MergeRequest>('post', `${mr(name, iid)}/suggestions`, {
    suggestions: [{ thread, note, index }],
  });

export const approve = (name: string, iid: number, head_sha: string) =>
  send<MergeRequest>('put', `${mr(name, iid)}/approval`, { head_sha });

export const unapprove = (name: string, iid: number) =>
  send<MergeRequest>('delete', `${mr(name, iid)}/approval`);

export const requestChanges = (name: string, iid: number, body: string) =>
  send<MergeRequest>('post', `${mr(name, iid)}/review`, { verdict: 'request_changes', body });

export const rebase = (name: string, iid: number) =>
  send<MergeRequest>('post', `${mr(name, iid)}/rebase`, {});

export const getConflicts = (name: string, iid: number) =>
  send<Conflicts>('get', `${mr(name, iid)}/conflicts`);

export const resolveConflicts = (
  name: string,
  iid: number,
  body: {
    head_sha: string;
    target_sha: string;
    files: { path: string; regions: RegionChoice[] }[];
  },
) => send<MergeRequest>('post', `${mr(name, iid)}/conflicts`, body);

export const merge = (
  name: string,
  iid: number,
  body: {
    head_sha: string;
    merge_message?: string;
    squash_message?: string;
    remove_source_branch?: boolean;
  },
) => send<MergeRequest>('post', `${mr(name, iid)}/merge`, body);
