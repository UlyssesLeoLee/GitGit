// Users, tokens, teams, members and the audit log — mirrors
// `src/server/identity_api.rs`.
import { getClient } from './client';

export const ROLES = ['guest', 'reporter', 'developer', 'maintainer', 'owner'] as const;
export type MemberRole = (typeof ROLES)[number];

export const SCOPES = ['read_repository', 'write_repository', 'read_api', 'api'] as const;
export type Scope = (typeof SCOPES)[number];

export const VISIBILITIES = ['private', 'internal', 'public'] as const;
export type Visibility = (typeof VISIBILITIES)[number];

export type SubjectKind = 'user' | 'team';

export interface Whoami {
  name: string;
  admin: boolean;
}

export interface User {
  name: string;
  kind: 'human' | 'service';
  /** The last three are `null` unless the caller is an administrator. */
  admin: boolean | null;
  disabled: boolean | null;
  created_at_unix_ms: number | null;
}

export interface Token {
  id: string;
  name: string;
  scopes: Scope[];
  created_at_unix_ms: number;
  expires_at_unix_ms: number | null;
}

export interface Member {
  kind: SubjectKind;
  name: string;
  role: MemberRole;
}

export interface AuditEntry {
  at_unix_ms: number;
  actor: string;
  action: string;
  target: string;
  detail?: string;
}

const user = (name: string) => `/users/${encodeURIComponent(name)}`;
const team = (name: string) => `/teams/${encodeURIComponent(name)}`;
const members = (repo: string) => `/repos/${encodeURIComponent(repo)}/members`;
const member = (repo: string, kind: SubjectKind, name: string) =>
  `${members(repo)}/${kind}/${encodeURIComponent(name)}`;

async function send<T>(
  method: 'get' | 'post' | 'put' | 'delete',
  url: string,
  data?: unknown,
): Promise<T> {
  const resp = await getClient().request<T>({ method, url, data });
  return resp.data;
}

export const whoami = () => send<Whoami>('get', '/user');

export const listUsers = () => send<User[]>('get', '/users');

/** Creates the user, or changes the flags that are given. */
export const putUser = (
  name: string,
  body: { kind?: User['kind']; admin?: boolean; disabled?: boolean },
) => send<null>('put', user(name), body);

export const removeUser = (name: string) => send<null>('delete', user(name));

export const listTokens = (name: string) => send<Token[]>('get', `${user(name)}/tokens`);

/** The answer holds the secret, which the server cannot show again. */
export const issueToken = (
  name: string,
  body: { name: string; scopes: Scope[]; expires_in_days?: number },
) => send<{ id: string; token: string }>('post', `${user(name)}/tokens`, body);

export const revokeToken = (name: string, id: string) =>
  send<null>('delete', `${user(name)}/tokens/${encodeURIComponent(id)}`);

/** Team name → its members. */
export const listTeams = () => send<Record<string, string[]>>('get', '/teams');

export const addTeam = (name: string) => send<null>('put', team(name));

export const removeTeam = (name: string) => send<null>('delete', team(name));

export const setTeamMember = (name: string, who: string, present: boolean) =>
  send<null>(present ? 'put' : 'delete', `${team(name)}/members/${encodeURIComponent(who)}`);

export const listMembers = (repo: string) => send<Member[]>('get', members(repo));

export const putMember = (repo: string, kind: SubjectKind, name: string, role: MemberRole) =>
  send<null>('put', member(repo, kind, name), { role });

export const removeMember = (repo: string, kind: SubjectKind, name: string) =>
  send<null>('delete', member(repo, kind, name));

export const createRepo = (name: string, visibility: Visibility) =>
  send<{ name: string }>('post', '/repos', { name, visibility });

export const auditLog = () => send<AuditEntry[]>('get', '/audit');
