import { beforeEach, describe, expect, it, vi } from 'vitest';
import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import type { ReactElement } from 'react';
import { AuditLog } from '@/routes/AuditLog';
import { Home } from '@/routes/Home';
import { Members } from '@/routes/Members';
import { Teams } from '@/routes/Teams';
import { Users } from '@/routes/Users';
import { useLocaleStore } from '@/stores/locale';
import { useToastsStore } from '@/stores/toasts';

const { identity, repos } = vi.hoisted(() => {
  const mocks = () =>
    new Proxy({} as Record<string, ReturnType<typeof vi.fn>>, {
      get: (all, name: string) => (all[name] ??= vi.fn()),
      has: () => true,
    });
  return { identity: mocks(), repos: mocks() };
});
vi.mock('@/api', () => ({ identity, repos }));

const user = (name: string, over = {}) => ({
  name,
  kind: 'human',
  admin: false,
  disabled: false,
  created_at_unix_ms: 1,
  ...over,
});

function show(page: ReactElement, path = '/', at = '/') {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[at]}>
        <Routes>
          <Route path={path} element={page} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  vi.resetAllMocks();
  useLocaleStore.setState({ locale: 'en' });
  useToastsStore.getState().clear();
  vi.spyOn(window, 'confirm').mockReturnValue(true);
  identity.whoami!.mockResolvedValue({ name: 'root', admin: true });
});

describe('Members', () => {
  it('adds, changes and removes members', async () => {
    identity.listMembers!.mockResolvedValue([{ kind: 'team', name: 'core', role: 'reporter' }]);
    show(<Members />, '/repos/:name/members', '/repos/demo/members');
    await userEvent.selectOptions(await screen.findByLabelText('Role of core'), 'owner');
    expect(identity.putMember).toHaveBeenLastCalledWith('demo', 'team', 'core', 'owner');

    await userEvent.type(screen.getByLabelText('User or team name'), 'ann');
    await userEvent.click(screen.getByRole('button', { name: 'Add member' }));
    expect(identity.putMember).toHaveBeenLastCalledWith('demo', 'user', 'ann', 'developer');

    await userEvent.click(screen.getByRole('button', { name: 'Remove core' }));
    expect(identity.removeMember).toHaveBeenCalledWith('demo', 'team', 'core');
  });
});

describe('Users', () => {
  it('changes flags and refuses to overwrite an existing user', async () => {
    identity.listUsers!.mockResolvedValue([user('ann')]);
    show(<Users />);
    await userEvent.click(await screen.findByRole('button', { name: 'Disable' }));
    expect(identity.putUser).toHaveBeenLastCalledWith('ann', { disabled: true });

    await userEvent.type(screen.getByLabelText('User name'), 'ann');
    await userEvent.click(screen.getByRole('button', { name: 'Add user' }));
    await waitFor(() => expect(useToastsStore.getState().toasts).toHaveLength(1));
    expect(identity.putUser).toHaveBeenCalledTimes(1);
  });

  it('makes an administrator, revokes a token and removes the user', async () => {
    identity.listUsers!.mockResolvedValue([user('ann')]);
    identity.listTokens!.mockResolvedValue([
      { id: 't1', name: 'ci', scopes: ['api'], created_at_unix_ms: 1, expires_at_unix_ms: null },
    ]);
    show(<Users />);
    await userEvent.click(await screen.findByRole('button', { name: 'Make administrator' }));
    expect(identity.putUser).toHaveBeenLastCalledWith('ann', { admin: true });
    await userEvent.click(screen.getByRole('button', { name: 'Tokens' }));
    await userEvent.click(await screen.findByRole('button', { name: 'Revoke ci' }));
    expect(identity.revokeToken).toHaveBeenCalledWith('ann', 't1');
    await userEvent.click(screen.getByRole('button', { name: 'Remove ann' }));
    expect(identity.removeUser).toHaveBeenCalledWith('ann');
  });

  it('shows the secret of a new token', async () => {
    identity.listUsers!.mockResolvedValue([user('ann')]);
    identity.listTokens!.mockResolvedValue([]);
    identity.issueToken!.mockResolvedValue({ id: '1', token: 'secret-once' });
    show(<Users />);
    await userEvent.click(await screen.findByRole('button', { name: 'Tokens' }));
    const form = screen.getByRole('form', { name: 'Create token' });
    await userEvent.type(within(form).getByLabelText('Token name'), 'ci');
    await userEvent.click(within(form).getByLabelText('write_repository'));
    await userEvent.click(within(form).getByRole('button', { name: 'Create token' }));
    expect(await screen.findByText('secret-once')).toBeInTheDocument();
    expect(identity.issueToken).toHaveBeenCalledWith('ann', {
      name: 'ci',
      scopes: ['read_repository', 'write_repository'],
      expires_in_days: 30,
    });
  });

  it('offers no changes to somebody who is not an administrator', async () => {
    identity.whoami!.mockResolvedValue({ name: 'bob', admin: false });
    identity.listUsers!.mockResolvedValue([
      user('ann', { admin: null, disabled: null, created_at_unix_ms: null }),
    ]);
    show(<Users />);
    expect(await screen.findByText('ann')).toBeInTheDocument();
    expect(screen.queryByRole('button')).toBeNull();
  });
});

describe('Teams', () => {
  it('adds a member to a team', async () => {
    identity.listTeams!.mockResolvedValue({ core: ['ann'] });
    show(<Teams />);
    const card = await screen.findByRole('article', { name: 'core' });
    await userEvent.type(await within(card).findByLabelText('User name'), 'bob');
    await userEvent.click(within(card).getByRole('button', { name: 'Add member' }));
    expect(identity.setTeamMember).toHaveBeenCalledWith('core', 'bob', true);

    await userEvent.click(within(card).getByRole('button', { name: 'Remove ann' }));
    expect(identity.setTeamMember).toHaveBeenLastCalledWith('core', 'ann', false);

    await userEvent.type(screen.getByLabelText('Team name'), 'docs');
    await userEvent.click(screen.getByRole('button', { name: 'Add team' }));
    expect(identity.addTeam).toHaveBeenCalledWith('docs');

    await userEvent.click(within(card).getByRole('button', { name: 'Remove core' }));
    expect(identity.removeTeam).toHaveBeenCalledWith('core');
  });
});

describe('AuditLog', () => {
  it('lists who did what', async () => {
    identity.auditLog!.mockResolvedValue([
      { at_unix_ms: 1, actor: 'root', action: 'user.add', target: 'ann' },
    ]);
    show(<AuditLog />);
    expect(await screen.findByText('user.add')).toBeInTheDocument();
  });
});

describe('Home', () => {
  it('creates a repository and filters the list', async () => {
    repos.listRepos!.mockResolvedValue(
      ['alpha', 'beta'].map((name) => ({
        name,
        path: '',
        head_ref: null,
        head_sha: null,
        ref_count: 0,
      })),
    );
    show(<Home />);
    await userEvent.type(await screen.findByLabelText('Filter by name'), 'BET');
    expect(screen.queryByText('alpha')).toBeNull();
    await userEvent.click(screen.getByRole('button', { name: 'New repository' }));
    await userEvent.type(screen.getByLabelText('Repository name'), 'gamma');
    await userEvent.click(screen.getByRole('button', { name: 'Create repository' }));
    expect(identity.createRepo).toHaveBeenCalledWith('gamma', 'private');
  });
});
