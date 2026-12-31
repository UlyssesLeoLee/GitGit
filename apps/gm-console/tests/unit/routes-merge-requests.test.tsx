import { beforeEach, describe, expect, it, vi } from 'vitest';
import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import type { MergeRequest, RepoSettings as Settings } from '@/api/projects';
import { MergeRequestDetail } from '@/routes/MergeRequestDetail';
import { MergeRequests } from '@/routes/MergeRequests';
import { NewMergeRequest } from '@/routes/NewMergeRequest';
import { RepoSettings } from '@/routes/RepoSettings';
import { splitSuggestions } from '@/lib/suggestions';
import { MESSAGES } from '@/i18n/runtime';
import { useCredentialsStore } from '@/stores/credentials';
import { useLocaleStore } from '@/stores/locale';
import { useToastsStore } from '@/stores/toasts';

const projects = vi.hoisted(
  () =>
    new Proxy({} as Record<string, ReturnType<typeof vi.fn>>, {
      get: (all, name: string) => (all[name] ??= vi.fn()),
      has: () => true,
    }),
);
vi.mock('@/api', () => ({ projects }));

const HEAD = 'a'.repeat(40);

function mr(over: Partial<MergeRequest> = {}): MergeRequest {
  return {
    iid: 7,
    title: 'Add login',
    description: 'why',
    author: 'dev',
    source_branch: 'feat',
    target_branch: 'main',
    state: 'opened',
    draft: false,
    squash: null,
    remove_source_branch: true,
    created_at: 1,
    updated_at: 1,
    head_sha: HEAD,
    target_sha: 'b'.repeat(40),
    reviewers: [],
    assignees: [],
    approvals: [],
    changes_requested: [],
    threads: [],
    versions: [{ base: 'c'.repeat(40), head: HEAD, at: 1 }],
    events: [{ at: 1, actor: 'dev', kind: 'opened' }],
    merged: null,
    mergeable: true,
    checks: [{ name: 'has_commits', ok: true }],
    approval_rules: [],
    can: { edit: true, merge: true, approve: true, push_to_source: true },
    source_exists: true,
    commits: 1,
    behind: 0,
    method: 'merge',
    will_squash: false,
    merge_message: 'Merge',
    squash_message: 'Add login',
    ...over,
  };
}

function open(path: string) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[path]}>
        <Routes>
          <Route path="/repos/:name/merge_requests" element={<MergeRequests />} />
          <Route path="/repos/:name/merge_requests/new" element={<NewMergeRequest />} />
          <Route path="/repos/:name/merge_requests/:iid" element={<MergeRequestDetail />} />
          <Route path="/repos/:name/settings" element={<RepoSettings />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const fn = (name: string) => projects[name] as ReturnType<typeof vi.fn>;

beforeEach(() => {
  vi.resetAllMocks();
  useToastsStore.getState().clear();
  useLocaleStore.setState({ locale: 'en' });
  useCredentialsStore.setState({ credential: { user: 'max', password: 'x' } });
});

describe('merge requests', () => {
  it('lists them and filters by state', async () => {
    fn('listMergeRequests').mockResolvedValue([{ ...mr(), approvals: 1, unresolved: 2 }]);
    open('/repos/demo/merge_requests');
    expect(await screen.findByRole('link', { name: 'Add login' })).toHaveAttribute(
      'href',
      '/repos/demo/merge_requests/7',
    );
    expect(screen.getByText('2 unresolved')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'All' }));
    await waitFor(() =>
      expect(fn('listMergeRequests')).toHaveBeenLastCalledWith('demo', undefined),
    );
  });

  it('opens a new one against the default branch', async () => {
    fn('listBranches').mockResolvedValue([
      { name: 'main', default: true },
      { name: 'feat', default: false },
    ]);
    fn('createMergeRequest').mockResolvedValue(mr());
    fn('getMergeRequest').mockResolvedValue(mr());
    open('/repos/demo/merge_requests/new');
    await userEvent.selectOptions(await screen.findByLabelText('Source branch'), 'feat');
    await userEvent.type(screen.getByLabelText('Title'), 'Add login');
    await userEvent.type(screen.getByLabelText('Reviewers'), 'ann, bob');
    await userEvent.click(screen.getByRole('button', { name: 'Create merge request' }));
    expect(await screen.findByText('!7')).toBeInTheDocument();
    expect(fn('createMergeRequest')).toHaveBeenCalledWith(
      'demo',
      expect.objectContaining({
        source_branch: 'feat',
        target_branch: 'main',
        reviewers: ['ann', 'bob'],
      }),
    );
  });

  it('merges exactly the commit that is shown', async () => {
    fn('getMergeRequest').mockResolvedValue(mr());
    fn('merge').mockResolvedValue(
      mr({ state: 'merged', merged: { by: 'max', at: 2, sha: 'd'.repeat(40) } }),
    );
    open('/repos/demo/merge_requests/7');
    await userEvent.click(await screen.findByRole('button', { name: 'Merge' }));
    expect(fn('merge')).toHaveBeenCalledWith(
      'demo',
      7,
      expect.objectContaining({ head_sha: HEAD, remove_source_branch: true }),
    );
    expect(await screen.findByText(/Merged by max/)).toBeInTheDocument();
  });

  it('says what blocks a merge and keeps the button off', async () => {
    fn('getMergeRequest').mockResolvedValue(
      mr({
        mergeable: false,
        checks: [
          { name: 'approved', ok: false, detail: 'security' },
          { name: 'no_conflicts', ok: false, detail: 'a.txt' },
        ],
      }),
    );
    open('/repos/demo/merge_requests/7');
    expect(await screen.findByText(/Approval missing: security/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Merge' })).toBeDisabled();
    expect(screen.getByRole('tab', { name: 'Conflicts' })).toBeInTheDocument();
  });

  it('shows the server’s reason when an action is refused', async () => {
    fn('getMergeRequest').mockResolvedValue(mr());
    fn('approve').mockRejectedValue(new Error('new commits; review them first'));
    open('/repos/demo/merge_requests/7');
    await userEvent.click(await screen.findByRole('button', { name: 'Approve' }));
    await waitFor(() =>
      expect(useToastsStore.getState().toasts[0]?.message).toBe('new commits; review them first'),
    );
    expect(fn('getMergeRequest')).toHaveBeenCalledTimes(2);
  });

  it('edits, replies to, resolves and deletes in a discussion', async () => {
    const note = {
      id: 2,
      author: 'max',
      body: 'why?',
      created_at: 1,
      edited_at: null,
      applied: [],
    };
    const current = mr({
      threads: [{ id: 1, position: null, resolvable: true, resolved_by: null, notes: [note] }],
    });
    vi.spyOn(window, 'confirm').mockReturnValue(true);
    fn('getMergeRequest').mockResolvedValue(current);
    for (const name of ['editNote', 'replyToThread', 'deleteNote']) {
      fn(name).mockResolvedValue(current);
    }
    fn('resolveThread').mockResolvedValue(
      mr({ threads: [{ ...current.threads[0]!, resolved_by: 'max' }] }),
    );
    open('/repos/demo/merge_requests/7');
    const thread = await screen.findByRole('article', { name: 'Discussion' });

    await userEvent.click(within(thread).getByRole('button', { name: 'Edit' }));
    await userEvent.type(within(thread).getByLabelText('Comment'), '!');
    await userEvent.click(within(thread).getByRole('button', { name: 'Save' }));
    expect(fn('editNote')).toHaveBeenCalledWith('demo', 7, 1, 2, 'why?!');

    await userEvent.click(within(thread).getByRole('button', { name: 'Reply' }));
    await userEvent.type(within(thread).getByLabelText('Comment'), 'because');
    await userEvent.click(within(thread).getByRole('button', { name: 'Reply' }));
    expect(fn('replyToThread')).toHaveBeenCalledWith('demo', 7, 1, 'because');

    await userEvent.click(within(thread).getByRole('button', { name: 'Delete' }));
    expect(fn('deleteNote')).toHaveBeenCalledWith('demo', 7, 1, 2);

    await userEvent.click(within(thread).getByRole('button', { name: 'Resolve' }));
    expect(fn('resolveThread')).toHaveBeenCalledWith('demo', 7, 1, true);
    // A resolved discussion folds up, and can be opened again.
    const folded = await within(thread).findByRole('button', { name: /Resolved by max/ });
    expect(within(thread).queryByText('why?')).toBeNull();
    await userEvent.click(folded);
    expect(within(thread).getByText('why?')).toBeInTheDocument();
  });

  it('withdraws an approval, asks for changes, rebases and marks as ready', async () => {
    const approved = mr({
      author: 'dev',
      draft: true,
      behind: 2,
      mergeable: false,
      approvals: [{ user: 'max', at: 1, sha: HEAD }],
    });
    fn('getMergeRequest').mockResolvedValue(approved);
    fn('unapprove').mockResolvedValue({ ...approved, approvals: [] });
    for (const name of ['requestChanges', 'rebase', 'updateMergeRequest']) {
      fn(name).mockResolvedValue({ ...approved, approvals: [] });
    }
    open('/repos/demo/merge_requests/7');
    await userEvent.click(await screen.findByRole('button', { name: 'Withdraw approval' }));
    expect(fn('unapprove')).toHaveBeenCalledWith('demo', 7);

    await userEvent.click(await screen.findByRole('button', { name: 'Request changes' }));
    await userEvent.type(screen.getByLabelText('What should change?'), 'tests');
    await userEvent.click(screen.getAllByRole('button', { name: 'Request changes' })[1]!);
    expect(fn('requestChanges')).toHaveBeenCalledWith('demo', 7, 'tests');

    await userEvent.click(screen.getByRole('button', { name: 'Rebase' }));
    expect(fn('rebase')).toHaveBeenCalledWith('demo', 7);

    await userEvent.click(screen.getByRole('button', { name: 'Mark as ready' }));
    expect(fn('updateMergeRequest')).toHaveBeenCalledWith('demo', 7, { draft: false });
  });

  it('changes the title and reviewers, closes, and lists the commits', async () => {
    fn('getMergeRequest').mockResolvedValue(mr());
    fn('updateMergeRequest').mockResolvedValue(mr());
    fn('getMrCommits').mockResolvedValue([
      { sha: HEAD, author: 'dev', at: 1, message: 'First line\n\nbody' },
    ]);
    open('/repos/demo/merge_requests/7');
    await userEvent.click(await screen.findByRole('button', { name: 'Edit' }));
    await userEvent.type(screen.getByLabelText('Title'), ' page');
    await userEvent.type(screen.getByLabelText('Reviewers'), 'ann, bob');
    await userEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(fn('updateMergeRequest')).toHaveBeenLastCalledWith('demo', 7, {
      title: 'Add login page',
      description: 'why',
      reviewers: ['ann', 'bob'],
      target_branch: 'main',
      draft: false,
    });

    await userEvent.click(await screen.findByRole('button', { name: 'Close' }));
    expect(fn('updateMergeRequest')).toHaveBeenLastCalledWith('demo', 7, { state: 'closed' });

    await userEvent.click(screen.getByRole('tab', { name: 'Commits' }));
    expect(await screen.findByText('First line')).toBeInTheDocument();
  });

  it('comments on a line of the diff and applies a suggestion', async () => {
    const thread = {
      id: 1,
      position: { path: 'a.txt', side: 'new' as const, line: 2, outdated: false },
      resolvable: true,
      resolved_by: null,
      notes: [
        {
          id: 2,
          author: 'ann',
          body: 'try\n```suggestion\nbetter\n```',
          created_at: 1,
          edited_at: null,
          applied: [],
        },
      ],
    };
    fn('getMergeRequest').mockResolvedValue(mr({ threads: [thread] }));
    fn('addThread').mockResolvedValue(mr({ threads: [thread] }));
    fn('applySuggestion').mockResolvedValue(mr());
    fn('getMrDiff').mockResolvedValue([
      {
        old_path: 'a.txt',
        new_path: 'a.txt',
        status: 'modified',
        additions: 1,
        deletions: 1,
        binary: false,
        truncated: false,
        hunks: [
          {
            header: '@@ -1,2 +1,2 @@',
            lines: [
              { kind: ' ', old: 1, new: 1, text: 'one' },
              { kind: '-', old: 2, new: null, text: 'two' },
              { kind: '+', old: null, new: 2, text: 'TWO' },
            ],
          },
        ],
      },
    ]);
    open('/repos/demo/merge_requests/7');
    await userEvent.click(await screen.findByRole('tab', { name: 'Changes' }));
    const file = await screen.findByRole('region', { name: 'a.txt' });
    // Line 2 is both removed and added; the removed one comes first.
    await userEvent.click(
      within(file).getAllByRole('button', { name: 'Comment on line 2' })[0] as HTMLElement,
    );
    await userEvent.type(within(file).getByLabelText('Comment'), 'why?');
    await userEvent.click(within(file).getByRole('button', { name: 'Add comment' }));
    expect(fn('addThread')).toHaveBeenCalledWith('demo', 7, {
      body: 'why?',
      position: { side: 'old', line: 2, path: 'a.txt', head_sha: HEAD },
    });
    await userEvent.click(within(file).getByRole('button', { name: 'Apply' }));
    expect(fn('applySuggestion')).toHaveBeenCalledWith('demo', 7, 1, 2, 0);
  });

  it('commits a conflict resolution once every conflict is answered', async () => {
    const blocked = mr({ mergeable: false, checks: [{ name: 'no_conflicts', ok: false }] });
    fn('getMergeRequest').mockResolvedValue(blocked);
    fn('getConflicts').mockResolvedValue({
      head_sha: HEAD,
      target_sha: 'b'.repeat(40),
      files: [
        {
          path: 'a.txt',
          reason: null,
          merged: '',
          regions: [{ ours: 'F\n', base: 'x\n', theirs: 'M\n', scope: '', both: null }],
        },
      ],
    });
    fn('resolveConflicts').mockResolvedValue(mr());
    open('/repos/demo/merge_requests/7');
    await userEvent.click(await screen.findByRole('tab', { name: 'Conflicts' }));
    const commit = await screen.findByRole('button', { name: 'Commit to feat' });
    expect(commit).toBeDisabled();
    await userEvent.click(screen.getByRole('radio', { name: /main/ }));
    await userEvent.click(commit);
    expect(fn('resolveConflicts')).toHaveBeenCalledWith('demo', 7, {
      head_sha: HEAD,
      target_sha: 'b'.repeat(40),
      files: [{ path: 'a.txt', regions: [{ choice: 'theirs' }] }],
    });
  });
});

describe('repository rules', () => {
  it('saves one section with the revision it was read at', async () => {
    const everyone = { role: 'maintainer' as const, users: [], teams: [] };
    const settings: Settings = {
      revision: 4,
      protected_branches: [
        {
          pattern: 'main',
          push: everyone,
          merge: everyone,
          allow_force_push: false,
          code_owner_approval: false,
        },
      ],
      protected_tags: [],
      push_rules: {
        commit_message: '',
        commit_message_forbidden: '',
        branch_name: '',
        author_email: '',
        file_name_forbidden: '',
        max_file_size_mb: 0,
        deny_delete_tag: false,
        prevent_secrets: false,
        require_dco: false,
      },
      merge_requests: {
        method: 'merge',
        squash: 'allow',
        remove_source_branch: true,
        require_resolved_threads: false,
        approval_rules: [],
        prevent_author_approval: true,
        prevent_committer_approval: false,
        reset_approvals_on_push: true,
      },
      lfs: { enabled: true, max_file_size_mb: 0 },
    };
    fn('getSettings').mockResolvedValue(settings);
    fn('putSettings').mockResolvedValue({ ...settings, revision: 5 });
    open('/repos/demo/settings');
    const form = await screen.findByRole('form', { name: 'Protected branches' });
    const push = within(form).getByRole('group', { name: 'Allowed to push' });
    await userEvent.selectOptions(within(push).getByLabelText('Role'), '');
    await userEvent.type(within(push).getByLabelText('And these users'), 'ann');
    await userEvent.click(within(form).getByRole('button', { name: 'Save' }));
    expect(fn('putSettings')).toHaveBeenCalledWith('demo', 'protected_branches', 4, [
      expect.objectContaining({ push: { role: null, users: ['ann'], teams: [] } }),
    ]);
    // The next save uses the revision that came back.
    await userEvent.click(
      within(screen.getByRole('form', { name: 'Push rules' })).getByRole('button', {
        name: 'Save',
      }),
    );
    expect(fn('putSettings')).toHaveBeenLastCalledWith(
      'demo',
      'push_rules',
      5,
      settings.push_rules,
    );

    const tags = screen.getByRole('form', { name: 'Protected tags' });
    await userEvent.click(within(tags).getByRole('button', { name: 'Add rule' }));
    await userEvent.type(within(tags).getByLabelText('Tag or pattern (v*)'), 'v*');
    await userEvent.click(within(tags).getByRole('button', { name: 'Save' }));
    expect(fn('putSettings')).toHaveBeenLastCalledWith('demo', 'protected_tags', 5, [
      { pattern: 'v*', create: { role: 'maintainer', users: [], teams: [] } },
    ]);

    const merging = screen.getByRole('form', { name: 'Merge requests' });
    await userEvent.selectOptions(within(merging).getByLabelText('Merge method'), 'fast_forward');
    await userEvent.click(within(merging).getByLabelText('All threads must be resolved'));
    await userEvent.click(within(merging).getByRole('button', { name: 'Save' }));
    expect(fn('putSettings')).toHaveBeenLastCalledWith('demo', 'merge_requests', 5, {
      ...settings.merge_requests,
      method: 'fast_forward',
      require_resolved_threads: true,
    });

    await userEvent.click(within(form).getByRole('button', { name: 'Remove rule' }));
    expect(within(form).getByText('Nothing is protected')).toBeInTheDocument();
  });
});

describe('suggestions in a comment', () => {
  it('are read the way the server reads them', () => {
    const body =
      'Try:\n```suggestion:-1+2\nlet x = 1;\n```\nor\n````suggestion\n```\n````\n```suggestion:-101+0\nfar\n```\n```suggestion\nopen';
    const blocks = splitSuggestions(body).filter((p) => p.kind === 'suggestion');
    expect(blocks).toEqual([
      { kind: 'suggestion', index: 0, text: 'let x = 1;' },
      { kind: 'suggestion', index: 1, text: '```' },
    ]);
  });
});

it('has the same merge request texts in both languages', () => {
  const keys = (o: object): string[] =>
    Object.entries(o).flatMap(([k, v]) =>
      v && typeof v === 'object' ? keys(v).map((x) => `${k}.${x}`) : [k],
    );
  expect(keys(MESSAGES.en)).toEqual(keys(MESSAGES['zh-CN']));
});
