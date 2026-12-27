import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { __resetClientForTests, getClient } from '@/api/client';
import * as identity from '@/api/identity';
import * as projects from '@/api/projects';

let request: ReturnType<typeof vi.fn>;

beforeEach(() => {
  __resetClientForTests();
  request = vi.fn().mockResolvedValue({ data: 'answer' });
  getClient().request = request as never;
});

afterEach(() => __resetClientForTests());

/** What a call sends: `[method, url, body]`. */
async function sent(call: Promise<unknown>) {
  await expect(call).resolves.toBe('answer');
  const { method, url, data } = request.mock.lastCall![0] as Record<string, unknown>;
  return data === undefined ? [method, url] : [method, url, data];
}

const R = '/repos/a%2Fb';
const M = `${R}/merge_requests/3`;

describe('identity requests', () => {
  it.each([
    [() => identity.whoami(), ['get', '/user']],
    [() => identity.listUsers(), ['get', '/users']],
    [() => identity.putUser('a b', { admin: true }), ['put', '/users/a%20b', { admin: true }]],
    [() => identity.removeUser('ann'), ['delete', '/users/ann']],
    [() => identity.listTokens('ann'), ['get', '/users/ann/tokens']],
    [
      () => identity.issueToken('ann', { name: 'ci', scopes: ['api'] }),
      ['post', '/users/ann/tokens', { name: 'ci', scopes: ['api'] }],
    ],
    [() => identity.revokeToken('ann', 'x/1'), ['delete', '/users/ann/tokens/x%2F1']],
    [() => identity.listTeams(), ['get', '/teams']],
    [() => identity.addTeam('core'), ['put', '/teams/core']],
    [() => identity.removeTeam('core'), ['delete', '/teams/core']],
    [() => identity.setTeamMember('core', 'ann', true), ['put', '/teams/core/members/ann']],
    [() => identity.setTeamMember('core', 'ann', false), ['delete', '/teams/core/members/ann']],
    [() => identity.listMembers('a/b'), ['get', `${R}/members`]],
    [
      () => identity.putMember('a/b', 'team', 'core', 'owner'),
      ['put', `${R}/members/team/core`, { role: 'owner' }],
    ],
    [() => identity.removeMember('a/b', 'user', 'ann'), ['delete', `${R}/members/user/ann`]],
    [
      () => identity.createRepo('new', 'public'),
      ['post', '/repos', { name: 'new', visibility: 'public' }],
    ],
    [() => identity.auditLog(), ['get', '/audit']],
  ] as const)('%#', async (call, expected) => {
    expect(await sent(call())).toEqual(expected);
  });
});

describe('merge request and rule requests', () => {
  const at = { head_sha: 'h', target_sha: 't', files: [] };
  it.each([
    [() => projects.getSettings('a/b'), ['get', `${R}/settings`]],
    [
      () => projects.putSettings('a/b', 'push_rules', 4, {}),
      ['put', `${R}/settings/push_rules`, { revision: 4, value: {} }],
    ],
    [() => projects.listBranches('a/b'), ['get', `${R}/branches`]],
    [() => projects.deleteBranch('a/b', 'x'), ['delete', `${R}/branches`]],
    [() => projects.listMergeRequests('a/b', 'merged'), ['get', `${R}/merge_requests`]],
    [() => projects.getMergeRequest('a/b', 3), ['get', M]],
    [() => projects.updateMergeRequest('a/b', 3, { draft: true }), ['patch', M, { draft: true }]],
    [() => projects.getMrCommits('a/b', 3), ['get', `${M}/commits`]],
    [() => projects.getMrDiff('a/b', 3, 1), ['get', `${M}/diff`]],
    [() => projects.addThread('a/b', 3, { body: 'x' }), ['post', `${M}/threads`, { body: 'x' }]],
    [() => projects.replyToThread('a/b', 3, 5, 'x'), ['post', `${M}/threads/5`, { body: 'x' }]],
    [
      () => projects.resolveThread('a/b', 3, 5, true),
      ['put', `${M}/threads/5`, { resolved: true }],
    ],
    [
      () => projects.editNote('a/b', 3, 5, 6, 'x'),
      ['put', `${M}/threads/5/notes/6`, { body: 'x' }],
    ],
    [() => projects.deleteNote('a/b', 3, 5, 6), ['delete', `${M}/threads/5/notes/6`]],
    [
      () => projects.applySuggestion('a/b', 3, 5, 6, 0),
      ['post', `${M}/suggestions`, { suggestions: [{ thread: 5, note: 6, index: 0 }] }],
    ],
    [() => projects.approve('a/b', 3, 'h'), ['put', `${M}/approval`, { head_sha: 'h' }]],
    [() => projects.unapprove('a/b', 3), ['delete', `${M}/approval`]],
    [
      () => projects.requestChanges('a/b', 3, 'x'),
      ['post', `${M}/review`, { verdict: 'request_changes', body: 'x' }],
    ],
    [() => projects.rebase('a/b', 3), ['post', `${M}/rebase`, {}]],
    [() => projects.getConflicts('a/b', 3), ['get', `${M}/conflicts`]],
    [() => projects.resolveConflicts('a/b', 3, at), ['post', `${M}/conflicts`, at]],
    [() => projects.merge('a/b', 3, { head_sha: 'h' }), ['post', `${M}/merge`, { head_sha: 'h' }]],
  ] as const)('%#', async (call, expected) => {
    expect(await sent(call())).toEqual(expected);
  });
});
