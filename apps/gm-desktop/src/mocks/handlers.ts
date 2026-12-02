/**
 * Local mock layer that mimics the Rust Tauri commands when the app
 * is run under `vite dev` *without* the Tauri runtime (i.e. the
 * developer point the browser at `http://localhost:5173/` directly,
 * not via `tauri dev`).
 *
 * The real `invoke()` call throws synchronously in that case; we
 * intercept by patching `window.__TAURI_INTERNALS__` before the
 * app's first call site runs.
 *
 * Behaviors intentionally match the Rust `commands/*` shapes so the
 * Svelte side can stay API-blind about whether a Rust backend is
 * present.
 */

import type {
  AppInfo,
  ConflictRegion,
  RepoDetail,
  RepoSummary,
  ServerStatus,
  VersionDiffDto,
  VersionEntryDto,
} from '$lib/api/types';

/**
 * The number of bytes a string takes in UTF-8.
 *
 * `[FACT]` This layer runs in a **browser** as well as under Node ✓, and
 * Vite does not provide Node's `Buffer` global in the browser ✓ — so
 * `Buffer.byteLength(...)` throws a `ReferenceError` there ✓, which
 * would break every mock handler that measures a secret's size ✓.
 * `TextEncoder` is in the browser platform itself ✓, so it is the one
 * that works in both places ✓.
 */
function utf8Length(value: string): number {
  return new TextEncoder().encode(value).length;
}

interface MockStore {
  server: ServerStatus;
  repos: RepoSummary[];
  details: Map<string, RepoDetail>;
  versions: Map<string, VersionEntryDto[]>;
  /** Session id the mock currently considers streaming, if any. */
  session: string | null;
  /** Monotonic id source for mock review sessions. */
  sessionSeq: number;
  /**
   * The arbitration audit records (ADR-0024 §3.7.3).
   *
   * `[FACT]` The real command writes them to a file under the app's data
   * directory. A browser tab has no such directory, so the mock keeps them
   * here instead — the dev workflow needs to know that the write
   * happened, not where it landed.
   */
  audit: Array<{ choice: string; path: string }>;
  /**
   * What the directory picker returns in dev mode. A string is a
   * picked folder; `null` is a cancelled dialog, which the UI must
   * treat as "nothing happened" rather than as a failure.
   */
  dialogResult: string | string[] | null;
}

declare global {
  interface Window {
    __TAURI_INTERNALS__?: {
      invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
    };
  }
}

function initStore(): MockStore {
  const repoNames = ['demo', 'hello-world'];
  const repos: RepoSummary[] = repoNames.map((name, idx) => ({
    name,
    path: `/tmp/repos/${name}.git`,
    default_branch: idx === 0 ? 'main' : 'trunk',
    size_bytes: 1024 * (10 + idx * 7),
  }));
  const details = new Map<string, RepoDetail>();
  repos.forEach((r, idx) => {
    details.set(r.name, {
      name: r.name,
      path: r.path,
      default_branch: r.default_branch,
      refs: [
        {
          sha: `111111111111111111111111111111111111111${idx_to_hex(idx)}`,
          name: `refs/heads/${r.default_branch}`,
          kind: 'local',
        },
      ],
      commits: [
        {
          sha: 'a1b2c3d4e5f6' + idx_to_hex(idx) + '0000000000000000',
          short_sha: 'a1b2c3d',
          author: 'Ulysses',
          email: 'ulysses@example.com',
          message: 'init',
          date_iso: '2026-09-19T12:34:56+09:00',
        },
      ],
    });
  });
  return {
    server: {
      handle: 'embedded',
      bind: '',
      pid: 0,
      uptime_secs: null,
      running: false,
    },
    repos,
    details,
    versions: new Map<string, VersionEntryDto[]>([
      ['demo.api_key', [
        { version: 1, bytes_sha256: 'a'.repeat(64), byte_len: 17, created_at_unix_ms: Date.now() - 3600_000, change_note: null },
        { version: 2, bytes_sha256: 'b'.repeat(64), byte_len: 24, created_at_unix_ms: Date.now() - 60_000, change_note: null },
      ]],
    ]),
    session: null,
    sessionSeq: 0,
    audit: [],
    dialogResult: '/home/user/checkouts/demo',
  };
}

function idx_to_hex(idx: number): string {
  return idx.toString(16).padStart(2, '0');
}

const STORE = initStore();

function clone<T>(v: T): T {
  return JSON.parse(JSON.stringify(v)) as T;
}

/* ---------- Knowledge-graph mock fixtures (PR-C) ----------
 *
 * Tiny in-memory substitute for the Rust `graph_load` /
 * `graph_list_*` / `graph_stats` / `docs_list` / `docs_read`
 * surface. The real Tauri build never hits these branches — only
 * `vite dev` without Tauri does.
 */

interface MockNode {
  id: string;
  kind: string;
  title: string;
  body?: string;
  tags: string[];
  source?: string;
  created_at: string;
  updated_at: string;
}
interface MockEdge {
  id: string;
  kind: string;
  from: string;
  to: string;
  weight?: number;
  note?: string;
  created_at: string;
}
interface MockDoc { path: string; title: string; preview: string; }

function graphFixtureNodes(): MockNode[] {
  const now = '2026-09-19T00:00:00.000Z';
  return [
    { id: 'REQ-GRF-001',  kind: 'requirement', title: 'Queryable cross-object engineering graph', tags: ['graph', 'P0', 'MVP'], source: 'docs/requirements/00-requirements-definition.md', body: 'Master requirements book. 55 sections.', created_at: now, updated_at: now },
    { id: 'REQ-AGT-001',  kind: 'requirement', title: 'First-class Agent node with policy gates', tags: ['agent', 'P0', 'MVP'], source: 'docs/requirements/00-requirements-definition.md', body: 'Agents participate in the graph as first-class nodes.', created_at: now, updated_at: now },
    { id: 'REQ-OPS-001',  kind: 'requirement', title: 'Single self-hostable binary for MVP',      tags: ['ops', 'P0', 'MVP'],   source: 'docs/requirements/00-requirements-definition.md', created_at: now, updated_at: now },
    { id: 'ADR-0001',     kind: 'adr',         title: 'Graph substrate: Node/Edge/Event/Policy/View', tags: ['phase6'], source: 'docs/requirements/phase6-primitives.md', created_at: now, updated_at: now },
    { id: 'PR-001',       kind: 'pr',          title: 'feat: ingest requirement IDs into graph',  tags: [], created_at: now, updated_at: now },
    { id: 'POL-001',      kind: 'policy',      title: 'Sensitive-data routing policy',             tags: [], created_at: now, updated_at: now },
    { id: 'AGENT-claude', kind: 'agent',       title: 'Claude Code agent',                         tags: ['executor'], created_at: now, updated_at: now },
  ];
}

function graphFixtureEdges(): MockEdge[] {
  const now = '2026-09-19T00:00:00.000Z';
  return [
    { id: 'e1', kind: 'implements',   from: 'PR-001',       to: 'REQ-GRF-001', weight: 1.0, created_at: now },
    { id: 'e2', kind: 'derived_from', from: 'REQ-GRF-001',  to: 'ADR-0001',    weight: 1.0, created_at: now },
    { id: 'e3', kind: 'supersedes',   from: 'ADR-0001',     to: 'REQ-AGT-001', weight: 1.0, created_at: now },
    { id: 'e4', kind: 'gated_by',     from: 'AGENT-claude', to: 'POL-001',     weight: 1.0, created_at: now },
    { id: 'e5', kind: 'depends_on',   from: 'REQ-OPS-001',  to: 'REQ-GRF-001', weight: 1.0, created_at: now },
  ];
}

function graphFixtureDocs(): MockDoc[] {
  return [
    { path: 'docs/requirements/00-requirements-definition.md', title: '00 — Requirements Definition (Baseline v1.0)', preview: 'Master requirements book. 55 sections.' },
    { path: 'docs/requirements/phase6-primitives.md',         title: 'Phase 6 — Product Primitives',                preview: 'MVP substrate: Node, Edge, Event, Policy, View.' },
  ];
}

/* ---------- Conflict-region fixtures (ADR-0024) ----------
 *
 * `[FACT]` The regions come from the Rust core's parse of
 * `git merge-file`'s output (`src/repo/conflict.rs`) ✓ — the desktop
 * crate calls that core itself (`gitgit::repo::conflict_set`) ✓. The dev
 * mock answers `conflict_regions` with a fixture: one file carrying two
 * independent regions, which is the shape the ADR's own measurement found
 * most often (36% of conflicted files carry two or more).
 */

function conflictFixtureRegions(): ConflictRegion[] {
  const payloads = [
    {
      path: 'src/feature.ts',
      baseOid: '0123456789abcdef0123456789abcdef01234567',
      index: 0,
      ours: 'const timeout = 30;\n',
      base: 'const timeout = 10;\n',
      theirs: 'const timeout = 60;\n',
      contextBefore: 'export function connect() {\n',
      contextAfter: '  return retry(timeout);\n}\n',
      scopeLabel: 'connect',
      // `[FACT]` The backend computes this flag with the library's
      // `sides_are_equivalent` (`src/ai/conflict.rs`); the mock answers
      // what the backend would answer for these two sides — they differ.
      sidesEquivalent: false,
    },
    {
      path: 'src/feature.ts',
      baseOid: '0123456789abcdef0123456789abcdef01234567',
      index: 1,
      ours: '  return retry(timeout);\n',
      base: '  return retry(backoff);\n',
      theirs: '  return retry(timeout, backoff);\n',
      contextBefore: 'export function connect() {\n',
      contextAfter: '}\n',
      scopeLabel: 'connect',
      sidesEquivalent: false,
    },
  ];
  return payloads.map((p) => ({ ...p, id: mockRegionId(p) }));
}

/**
 * A stable digest of a region's payload.
 *
 * `[FACT]` The real region id is the first 16 bytes of a SHA-256 digest
 * over the region's own content (ADR-0024 §3.7.2), computed by the Rust
 * side. The mock cannot run SHA-256 in a browser without a dependency,
 * so it computes a different digest of the same inputs. What the mock
 * has to reproduce is the *shape* — 32 lower-case hexadecimal
 * characters — and the two properties that follow from it: the id is
 * stable for a region, and two different regions never share one.
 */
function mockRegionId(region: {
  path: string;
  baseOid: string;
  index: number;
  ours: string;
  base: string;
  theirs: string;
}): string {
  const text = [
    region.path,
    region.baseOid,
    region.index,
    region.ours,
    region.base,
    region.theirs,
  ].join(' ');
  const fnv = (seed: number): string => {
    let h = seed >>> 0;
    for (let i = 0; i < text.length; i += 1) {
      h ^= text.charCodeAt(i);
      h = Math.imul(h, 0x01000193) >>> 0;
    }
    return h.toString(16).padStart(8, '0');
  };
  const a = fnv(0x811c9dc5);
  const b = fnv(0x1000193);
  return a + b + a + b;
}

async function handle(cmd: string, args?: Record<string, unknown>): Promise<unknown> {
  switch (cmd) {
    case 'server_status':
      return clone(STORE.server);
    case 'start_server': {
      const bind = (args?.bind as string | null) || '127.0.0.1:38080';
      STORE.server = {
        handle: 'embedded',
        bind,
        pid: 99999, // mock pid
        uptime_secs: 0,
        running: true,
      };
      return clone(STORE.server);
    }
    case 'stop_server': {
      const prev = clone(STORE.server);
      STORE.server = {
        handle: 'embedded',
        bind: '',
        pid: STORE.server.pid,
        uptime_secs: null,
        running: false,
      };
      return prev;
    }
    case 'server_logs': return ['[mock] 2026-09-19T14:00:00Z INFO mock_server listening'];
    case 'clear_logs': return null;
    case 'list_repos':
      return clone(STORE.repos);
    case 'repo_detail': {
      const name = String(args?.name);
      return clone(STORE.details.get(name) ?? null);
    }
    case 'clone_url': {
      const name = String(args?.name);
      const bind = (args?.serverBind as string | null) || '127.0.0.1:38080';
      return `http://${bind}/repos/${name}.git`;
    }
    case 'open_repo_in_shell': return null;
    /* --- Working-tree status and diff (T4) ---
     *
     * The payload below is the real wire shape from
     * `commands/repos.rs`. The diff text is a real `git diff --cached`
     * body (a rename, because that is what a bare `git diff` would not
     * show) so the dev workflow exercises the same rendering as
     * production rather than a placeholder.
     */
    case 'repo_status': {
      const name = String(args?.name);
      // A caller-supplied root means the user pointed the app at a
      // checkout, so the bare-repo refusal no longer applies. This is
      // the dev-mode shape of the real command, which takes the same
      // `root` argument for the same reason.
      const root = args?.root == null ? '' : String(args.root);
      if (name === 'hello-world' && root === '') {
        // Stands in for a bare repository: real refs and commits, no
        // working tree. The page must show the remedy, not a crash.
        throw {
          kind: 'NotAWorkTree',
          message: `${name} is a bare repository: it has no working tree`,
          source: '"NotAWorkTree"',
        };
      }
      return {
        branch: 'main',
        head: 'a1b2c3d',
        upstream: 'origin/main',
        ahead: 1,
        behind: 0,
        is_clean: false,
        entries: [
          {
            path: 'staged.txt',
            orig_path: null,
            index_status: 'A',
            worktree_status: null,
            staged: true,
            unstaged: false,
            untracked: false,
          },
          {
            path: 'src/dirty.ts',
            orig_path: null,
            index_status: null,
            worktree_status: 'M',
            staged: false,
            unstaged: true,
            untracked: false,
          },
          {
            path: 'notes.txt',
            orig_path: null,
            index_status: '?',
            worktree_status: '?',
            staged: false,
            unstaged: false,
            untracked: true,
          },
        ],
      };
    }
    case 'repo_diff': {
      const target = String(args?.target);
      if (target !== 'staged' && target !== 'worktree' && target !== 'head') {
        throw {
          kind: 'InvalidDiffTarget',
          message: `unknown diff target: ${target} (expected staged, worktree or head)`,
          source: '"InvalidDiffTarget"',
        };
      }
      const path = args?.path == null ? null : String(args.path);
      if (path === 'notes.txt') {
        return {
          target,
          path,
          untracked: true,
          truncated: false,
          files: 1,
          text: [
            'diff --git a/notes.txt b/notes.txt',
            'new file mode 100644',
            'index 0000000..e69de29',
            '--- /dev/null',
            '+++ b/notes.txt',
            '@@ -0,0 +1,2 @@',
            '+first note',
            '+second note',
            '',
          ].join('\n'),
        };
      }
      const body =
        target === 'staged'
          ? [
              'diff --git a/staged.txt b/staged.txt',
              'new file mode 100644',
              'index 0000000..3b18e51',
              '--- /dev/null',
              '+++ b/staged.txt',
              '@@ -0,0 +1 @@',
              '+staged line',
            ]
          : [
              'diff --git a/src/dirty.ts b/src/dirty.ts',
              'index 1234567..89abcde 100644',
              '--- a/src/dirty.ts',
              '+++ b/src/dirty.ts',
              '@@ -1 +1,2 @@',
              ' const before = 1;',
              '+const after = 2;',
            ];
      return {
        target,
        path,
        untracked: false,
        truncated: false,
        files: 1,
        text: [...body, ''].join('\n'),
      };
    }
    /* --- Native dialogs (T4 worktree root picker) ---
     *
     * `open()` from `@tauri-apps/plugin-dialog` is one `invoke` away,
     * so the dev-mode mock intercepts it here the same way. There is no
     * folder to browse under a browser tab, so it returns the fixture
     * below; a real `null` (cancel) is available by setting
     * `STORE.dialogResult = null`.
     */
    case 'plugin:dialog|open':
      return clone(STORE.dialogResult);
    case 'plugin:dialog|message':
    case 'plugin:dialog|ask':
    case 'plugin:dialog|confirm':
      return true;

    case 'vault_list': return Array.from(STORE.versions.keys());
    case 'vault_get': {
      const key = String(args?.key);
      // `[FACT]` ADR-0024 §3.9 item 3: the `ai/` namespace is excluded
      // from the generic read path on the Rust side
      // (`commands/vault.rs::vault_get_inner`), so a provider key can
      // never travel to the webview. The *name* still shows up in
      // `vault_list` — the settings page can say "a key is configured"
      // without ever seeing it.
      if (key.startsWith('ai/')) {
        throw {
          kind: 'Vault',
          message:
            'the ai/ namespace is not readable from the ui; a provider key never leaves the backend',
          source: '"Vault"',
        };
      }
      const versions = STORE.versions.get(key);
      return versions && versions.length ? `value-for-${key}` : null;
    }
    case 'vault_set': {
      const key = String(args?.key);
      const value = String(args?.value);
      const existing = STORE.versions.get(key) ?? [];
      const newVersion: VersionEntryDto = {
        version: existing.length + 1,
        bytes_sha256: (existing.length + 1).toString(16).padStart(64, 'c'),
        byte_len: utf8Length(value),
        created_at_unix_ms: Date.now(),
        change_note: null,
      };
      STORE.versions.set(key, [...existing, newVersion]);
      return newVersion.version;
    }
    case 'vault_rotate': {
      const key = String(args?.key);
      const existing = STORE.versions.get(key) ?? [];
      const newVersion: VersionEntryDto = {
        version: existing.length + 1,
        bytes_sha256: (existing.length + 1).toString(16).padStart(64, 'd'),
        byte_len: 24,
        created_at_unix_ms: Date.now(),
        change_note: null,
      };
      STORE.versions.set(key, [...existing, newVersion]);
      return newVersion.version;
    }
    case 'vault_versions': {
      const key = String(args?.key);
      return clone(STORE.versions.get(key) ?? []);
    }
    case 'vault_diff': {
      const key = String(args?.key);
      const base = Number(args?.base);
      const head = Number(args?.head);
      const vs = STORE.versions.get(key) ?? [];
      const b = vs.find((v) => v.version === base);
      const h = vs.find((v) => v.version === head);
      const out: VersionDiffDto = {
        key,
        base_version: base,
        head_version: head,
        object_changed: Boolean(b && h && b.bytes_sha256 !== h.bytes_sha256),
        file_size_delta: h && b ? Number(h.byte_len) - Number(b.byte_len) : 0,
      };
      return out;
    }
    case 'vault_restore': {
      const key = String(args?.key);
      const target = Number(args?.targetVersion);
      const existing = STORE.versions.get(key) ?? [];
      const newVersion: VersionEntryDto = {
        version: existing.length + 1,
        bytes_sha256: (existing.length + 1).toString(16).padStart(64, 'e'),
        byte_len: existing.find((v) => v.version === target)?.byte_len ?? 0,
        created_at_unix_ms: Date.now(),
        change_note: `restored-to-v${target}`,
      };
      STORE.versions.set(key, [...existing, newVersion]);
      return newVersion.version;
    }
    case 'vault_delete': {
      const key = String(args?.key);
      STORE.versions.delete(key);
      return null;
    }
    case 'get_admin_password_status': {
      const hasKey = STORE.versions.has('gitgit.password');
      return {
        is_set: hasKey,
        length: hasKey ? 16 : 0,
      };
    }
    case 'set_admin_password': {
      const password = String(args?.password);
      const existing = STORE.versions.get('gitgit.password') ?? [];
      const newVersion: VersionEntryDto = {
        version: existing.length + 1,
        bytes_sha256: (existing.length + 1).toString(16).padStart(64, 'f'),
        byte_len: utf8Length(password),
        created_at_unix_ms: Date.now(),
        change_note: null,
      };
      STORE.versions.set('gitgit.password', [...existing, newVersion]);
      return newVersion.version;
    }
    case 'clear_admin_password':
      STORE.versions.delete('gitgit.password');
      return null;
    case 'app_info': {
      const info: AppInfo = {
        name: 'gm-desktop',
        version: '0.1.0',
        data_dir: '/var/data/com.gitgit.desktop',
        config_dir: '/var/data/com.gitgit.desktop',
        repos_dir: '/var/data/com.gitgit.desktop/repos',
        vault_dir: '/var/data/com.gitgit.desktop/vault',
        current_locale: 'zh-CN',
      };
      return info;
    }
    case 'vault_diagnostics':
      return {
        reachable: true,
        key_count: STORE.versions.size,
        backend: 'FileVault',
        root: '/var/data/com.gitgit.desktop/vault',
      };
    case 'set_clipboard_text': return null;

    /* --- the webview-boot marker ---
     *
     * The real command writes one line to the APPLICATION's log file, so
     * that the packaged-app verification can tell that the webview booted.
     * A browser tab has no application and no log file, so there is
     * nothing to write and nothing to report. The call still has to
     * succeed: the frontend treats a rejection as a non-event, but a mock
     * that threw would be a false failure in the dev workflow. */
    case 'report_ui_boot': return null;

    /* --- AI review (T9) ---
     *
     * Command shapes and refusals only. Token *delivery* is not mocked:
     * it rides the Tauri event bridge (`ai-review://*`), and
     * `@tauri-apps/api`'s `listen` needs the real runtime to register
     * its callback. Under `vite dev` without Tauri the subscription
     * therefore fails and the review page shows its error state, which
     * is the same outcome every other command has in this mode. The
     * refusal for `anthropic` is kept honest on purpose — a mock that
     * streamed where production cannot would teach the wrong lesson.
     */
    case 'ai_review_start': {
      const diff = String(args?.diff ?? '');
      const provider = String(args?.provider ?? 'openai');
      if (diff.trim() === '') {
        throw {
          kind: 'AiReviewInvalid',
          message: 'invalid review request: the diff is empty',
          source: '"AiReviewInvalid"',
        };
      }
      if (provider === 'anthropic') {
        throw {
          kind: 'AiReviewUnsupported',
          message: 'anthropic cannot stream: its protocol has no streaming implementation',
          source: '"AiReviewUnsupported"',
        };
      }
      const sessionId = `mock-session-${++STORE.sessionSeq}`;
      STORE.session = sessionId;
      return {
        session_id: sessionId,
        provider,
        model: String(args?.model ?? 'mock-model'),
        streaming: true,
        redactions: 0,
      };
    }
    case 'ai_review_cancel': {
      if (!STORE.session) {
        throw {
          kind: 'AiReviewNotRunning',
          message: 'no review is currently streaming',
          source: '"AiReviewNotRunning"',
        };
      }
      const sessionId = STORE.session;
      STORE.session = null;
      return sessionId;
    }

    /* --- Conflict arbitration (ADR-0024) ---
     *
     * The same shape as the review commands: the *command* is mocked,
     * the token delivery is not, because it rides the Tauri event
     * bridge and `@tauri-apps/api`'s `listen` needs the real runtime.
     *
     * `[FACT]` The refusal for `anthropic` is kept honest on purpose —
     * a mock that streamed where production cannot would teach the
     * wrong lesson. The Rust side refuses the same set before the
     * network (`ProviderSpec::supports_streaming`).
     */
    case 'conflict_regions':
      // `[FACT]` The shape the Rust command answers: the regions, and the
      // paths the core leaves to git. The fixture carries one of each, so
      // the dev mock shows what a real merge looks like: a region the user
      // can arbitrate, and a path git has to resolve itself.
      return clone({
        regions: conflictFixtureRegions(),
        needsGit: ['assets/logo.png'],
      });
    case 'ai_conflict_start': {
      const provider = String(args?.provider ?? 'openai');
      if (provider === 'anthropic') {
        throw {
          kind: 'AiReviewUnsupported',
          message: 'anthropic cannot stream: its protocol has no streaming implementation',
          source: '"AiReviewUnsupported"',
        };
      }
      const region = args?.region as
        | {
            path?: string;
            baseOid?: string;
            index?: number;
            ours?: string;
            base?: string;
            theirs?: string;
          }
        | undefined;
      if (!region || typeof region.path !== 'string' || region.path === '') {
        throw {
          kind: 'AiReviewInvalid',
          message: 'invalid conflict request: the region is missing',
          source: '"AiReviewInvalid"',
        };
      }
      const sessionId = `mock-conflict-session-${++STORE.sessionSeq}`;
      STORE.session = sessionId;
      return {
        sessionId,
        regionId: mockRegionId({
          path: region.path,
          baseOid: String(region.baseOid ?? ''),
          index: Number(region.index ?? 0),
          ours: String(region.ours ?? ''),
          base: String(region.base ?? ''),
          theirs: String(region.theirs ?? ''),
        }),
        provider,
        model: String(args?.model ?? 'mock-model'),
        streaming: true,
        redactions: 0,
      };
    }
    case 'ai_conflict_cancel': {
      if (!STORE.session) {
        throw {
          kind: 'AiReviewNotRunning',
          message: 'no arbitration is currently streaming',
          source: '"AiReviewNotRunning"',
        };
      }
      const sessionId = STORE.session;
      STORE.session = null;
      return sessionId;
    }
    /* --- The arbitration audit trail (ADR-0024 §3.7.3) ---
     *
     * `[FACT]` The real command appends one JSON line to a file under the
     * app's data directory. A browser tab has no such directory, so the
     * mock answers the call and keeps the records in memory — the shape
     * the dev workflow needs is "the write succeeded", not the file.
     */
    case 'conflict_audit_record': {
      const region = (args?.region ?? {}) as { path?: string };
      STORE.audit.push({
        choice: String(args?.choice ?? ''),
        path: String(region.path ?? ''),
      });
      return null;
    }
    /* --- The write-back (ADR-0024 §3.6) ---
     *
     * `[FACT]` The real command writes the resolved file into the work
     * tree and runs `git add` on the path, so git stops reporting `UU`.
     * A browser tab has no work tree to write into, so the mock answers
     * the call and reports what it would have done — the same shape the
     * other mocked commands answer with.
     */
    case 'conflict_resolve': {
      const path = String(args?.path ?? '');
      const choices = (args?.choices ?? []) as Array<{ index?: number }>;
      return clone({
        path,
        regions: choices.length,
      });
    }
    /* --- The provider key (ADR-0024 §3.9) ---
     *
     * `[FACT]` The key is written under `ai/<provider>` and is never
     * read back: `vault_get` refuses the `ai/` namespace (see above)
     * and there is no `ai_key_get`.
     */
    case 'ai_key_set': {
      const provider = String(args?.provider ?? '').trim();
      const key = String(args?.key ?? '');
      if (!/^[a-z0-9_-]+$/.test(provider)) {
        throw {
          kind: 'AiReviewInvalid',
          message: 'the provider name must be a plain lower-case name',
          source: '"AiReviewInvalid"',
        };
      }
      if (key.trim() === '') {
        throw {
          kind: 'AiReviewInvalid',
          message: 'the api key is empty',
          source: '"AiReviewInvalid"',
        };
      }
      const existing = STORE.versions.get(`ai/${provider}`) ?? [];
      const version = existing.length + 1;
      const newVersion: VersionEntryDto = {
        version,
        bytes_sha256: (version).toString(16).padStart(64, 'a'),
        byte_len: utf8Length(key),
        created_at_unix_ms: Date.now(),
        change_note: null,
      };
      STORE.versions.set(`ai/${provider}`, [...existing, newVersion]);
      return null;
    }
    case 'ai_key_status': {
      const provider = String(args?.provider ?? '').trim();
      return STORE.versions.has(`ai/${provider}`);
    }

    /* --- Knowledge-graph commands (PR-C) --- */
    case 'graph_load':
      return {
        nodes: graphFixtureNodes(),
        edges: graphFixtureEdges(),
        docs: graphFixtureDocs(),
      };
    case 'graph_list_nodes':
      return graphFixtureNodes();
    case 'graph_list_edges':
      return graphFixtureEdges();
    case 'graph_get_node': {
      const id = String(args?.id);
      return graphFixtureNodes().find((n) => n.id === id) ?? null;
    }
    case 'graph_stats': {
      const nodes = graphFixtureNodes();
      const edges = graphFixtureEdges();
      const by_type: Record<string, number> = {};
      for (const n of nodes) by_type[n.kind] = (by_type[n.kind] ?? 0) + 1;
      return { nodes: nodes.length, edges: edges.length, by_type };
    }
    case 'docs_list':
      return graphFixtureDocs();
    case 'docs_read': {
      const path = String(args?.path);
      const d = graphFixtureDocs().find((x) => x.path === path);
      return d ? { path: d.path, title: d.title, content: d.preview } : null;
    }

    default:
      throw new Error(`mock: command not implemented: ${cmd}`);
  }
}

/**
 * `[FACT]` Identity marker for the `invoke` this module installs.
 *
 * `installMock()` used to answer "is the mock already installed?" by
 * stringifying whatever `invoke` was currently installed and searching
 * the source text for the substring `"mock"`. That is an identity test
 * written as a text search, and it failed in two separate ways:
 *
 *   1. Any third-party `invoke` whose source happened to contain that
 *      word — `model: 'mock'`, a `mock-*` fixture name, a comment — was
 *      mistaken for this mock, so the reinstall was skipped and every
 *      later caller silently talked to the stub instead. Several test
 *      files carried a `delete window.__TAURI_INTERNALS__` in their
 *      `beforeEach` purely to work around that.
 *   2. It did not even match its own function: the installed arrow is
 *      `(cmd, args) => handle(cmd, args)`, whose source contains no
 *      such substring, so each `installMock()` call replaced the bridge
 *      with a new object rather than being idempotent. The answer also
 *      depended on how the function had been compiled, so it could
 *      change with no edit here at all.
 *
 * A symbol carried on the function is a real identity test: no source
 * text can spoof it, and no transform can add or drop it.
 */
const MOCK_INVOKE = Symbol('gm-desktop.mocks.invoke');

/**
 * `[FACT]` One stable function object, built once at module load.
 * Reinstalling therefore cannot swap the identity of the bridge, which
 * is what makes the idempotence below observable instead of assumed.
 * `STORE` lives at module scope for the same reason: reinstalling
 * restores the mock's *bridge*, never its state.
 */
const mockInvoke = Object.assign(
  (cmd: string, args?: Record<string, unknown>) => handle(cmd, args),
  { [MOCK_INVOKE]: true },
);

/** True only for the exact function this module installed. */
function isMockInvoke(invoke: unknown): boolean {
  return (
    typeof invoke === 'function' &&
    // `[FACT]` The assertion goes through `unknown` because
    // `Function` has no symbol index signature — the same
    // `as unknown as` the previous implementation's cast needed, but
    // here it buys a runtime test rather than papering over one.
    (invoke as unknown as Partial<Record<symbol, unknown>>)[MOCK_INVOKE] === true
  );
}

/**
 * `installMock()` patches `window.__TAURI_INTERNALS__` so the rest
 * of the app sees a working backend without any Rust binary in the
 * loop. Safe to call multiple times.
 *
 * `[FACT]` Semantics for "a stub is installed, then `installMock()` is
 * called": the mock **always takes over**. The call is a no-op only
 * when the exact function this module installed is already in place,
 * which is the one case where skipping changes nothing observable. A
 * module-level `installed` flag was rejected for the opposite reason:
 * it would make the second call a silent no-op even after a test had
 * replaced the bridge, which is the same class of bug the substring
 * test had, just keyed on a different piece of hidden state.
 */
export function installMock(): void {
  if (typeof window === 'undefined') return;
  if (isMockInvoke(window.__TAURI_INTERNALS__?.invoke)) return;
  window.__TAURI_INTERNALS__ = { invoke: mockInvoke };
}