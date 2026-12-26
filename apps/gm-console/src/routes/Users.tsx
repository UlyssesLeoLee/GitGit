import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { identity } from '@/api';
import { SCOPES, type Scope, type User } from '@/api/identity';
import { Avatar, CopyButton, EmptyState, ErrorState, Loading } from '@/components';
import { formatUnixMs } from '@/lib/format';
import { useAction } from '@/lib/useAction';
import { useTranslate } from '@/i18n/runtime';

/** The access tokens of one user. A new one's secret is shown once. */
function Tokens({ user }: { user: string }) {
  const t = useTranslate();
  const { busy, act } = useAction('tokens');
  const [name, setName] = useState('');
  const [days, setDays] = useState('30');
  const [scopes, setScopes] = useState<Scope[]>(['read_repository']);
  const [secret, setSecret] = useState<string | null>(null);
  const query = useQuery({
    queryKey: ['tokens', user],
    queryFn: () => identity.listTokens(user),
  });

  return (
    <div className="w-full space-y-4 border-t-2 border-dashed border-slate-300 pt-4 dark:border-slate-600">
      {query.isLoading ? <Loading label={t('app.states.loading')} /> : null}
      {query.isError ? <ErrorState error={query.error} onRetry={() => query.refetch()} /> : null}
      {query.data?.length === 0 ? <p className="text-sm">{t('admin.noTokens')}</p> : null}
      <ul className="space-y-2">
        {query.data?.map((token) => (
          <li key={token.id} className="flex flex-wrap items-center gap-2 text-sm">
            <strong>{token.name}</strong>
            {token.scopes.map((s) => (
              <span key={s} className="badge-info font-mono">
                {s}
              </span>
            ))}
            <span className="flex-1 text-xs text-slate-600 dark:text-slate-300">
              {token.expires_at_unix_ms
                ? t('admin.expires', [formatUnixMs(token.expires_at_unix_ms)])
                : t('admin.neverExpires')}
            </span>
            <button
              type="button"
              className="btn-danger px-3 py-1"
              aria-label={t('admin.revokeNamed', [token.name])}
              disabled={busy}
              onClick={() => {
                if (window.confirm(t('admin.revokeNamed', [token.name]))) {
                  void act(() => identity.revokeToken(user, token.id));
                }
              }}
            >
              {t('admin.revoke')}
            </button>
          </li>
        ))}
      </ul>
      {secret ? (
        <div role="status" className="ink space-y-2 rounded-xl bg-hero-yellow p-3 text-ink">
          <p className="text-sm font-bold">{t('admin.tokenOnce')}</p>
          <div className="flex flex-wrap items-center gap-3">
            <code className="min-w-0 flex-1 break-all text-sm">{secret}</code>
            <CopyButton
              text={secret}
              label={t('app.actions.copy')}
              copiedLabel={t('app.actions.copied')}
            />
          </div>
        </div>
      ) : null}
      <form
        className="flex flex-wrap items-end gap-3"
        aria-label={t('admin.newToken')}
        onSubmit={(event) => {
          event.preventDefault();
          void act(async () => {
            const issued = await identity.issueToken(user, {
              name: name.trim(),
              scopes,
              ...(days ? { expires_in_days: Number(days) } : {}),
            });
            setSecret(issued.token);
            setName('');
          });
        }}
      >
        <label className="min-w-[10rem] flex-1 text-xs font-bold">
          {t('admin.tokenName')}
          <input
            className="input mt-1"
            required
            value={name}
            onChange={(e) => setName(e.target.value)}
          />
        </label>
        <label className="w-40 text-xs font-bold">
          {t('admin.days')}
          <input
            className="input mt-1"
            type="number"
            min={1}
            max={65535}
            value={days}
            onChange={(e) => setDays(e.target.value)}
          />
        </label>
        <fieldset className="flex flex-wrap gap-3 text-sm">
          <legend className="mb-1 text-xs font-bold">{t('admin.scopes')}</legend>
          {SCOPES.map((s) => (
            <label key={s} className="flex items-center gap-1 font-mono text-xs">
              <input
                type="checkbox"
                checked={scopes.includes(s)}
                onChange={(e) =>
                  setScopes(e.target.checked ? [...scopes, s] : scopes.filter((x) => x !== s))
                }
              />
              {s}
            </label>
          ))}
        </fieldset>
        <button type="submit" className="btn-primary" disabled={busy || scopes.length === 0}>
          {t('admin.newToken')}
        </button>
      </form>
    </div>
  );
}

function Row({ user, me }: { user: User; me: { name: string; admin: boolean } | undefined }) {
  const t = useTranslate();
  const { busy, act } = useAction('users');
  const [open, setOpen] = useState(false);
  const change = (body: { admin?: boolean; disabled?: boolean }) =>
    void act(() => identity.putUser(user.name, body));

  return (
    <li className="flex flex-wrap items-center gap-3">
      <Avatar name={user.name} round />
      <div className="min-w-[10rem] flex-1">
        <p className="truncate font-bold">{user.name}</p>
        {user.created_at_unix_ms ? (
          <p className="text-xs text-slate-600 dark:text-slate-300">
            {t('admin.created', [formatUnixMs(user.created_at_unix_ms)])}
          </p>
        ) : null}
      </div>
      {user.kind === 'service' ? <span className="badge-info">{t('admin.service')}</span> : null}
      {user.admin ? <span className="badge-warning">{t('admin.administrator')}</span> : null}
      {user.disabled ? <span className="badge-danger">{t('admin.disabled')}</span> : null}
      {me?.admin || me?.name === user.name ? (
        <button
          type="button"
          className="btn-secondary px-3 py-1"
          aria-expanded={open}
          onClick={() => setOpen(!open)}
        >
          {t('admin.tokens')}
        </button>
      ) : null}
      {me?.admin ? (
        <>
          <button
            type="button"
            className="btn-secondary px-3 py-1"
            disabled={busy}
            onClick={() => change({ admin: !user.admin })}
          >
            {user.admin ? t('admin.dropAdmin') : t('admin.makeAdmin')}
          </button>
          <button
            type="button"
            className="btn-secondary px-3 py-1"
            disabled={busy}
            onClick={() => change({ disabled: !user.disabled })}
          >
            {user.disabled ? t('admin.enable') : t('admin.disable')}
          </button>
          <button
            type="button"
            className="btn-danger px-3 py-1"
            aria-label={t('admin.removeNamed', [user.name])}
            disabled={busy}
            onClick={() => {
              if (window.confirm(t('admin.removeUserConfirm', [user.name]))) {
                void act(() => identity.removeUser(user.name));
              }
            }}
          >
            {t('admin.remove')}
          </button>
        </>
      ) : null}
      {open ? <Tokens user={user.name} /> : null}
    </li>
  );
}

/** Every account on the server, and their access tokens. */
export function Users() {
  const t = useTranslate();
  const { busy, act } = useAction('users');
  const [name, setName] = useState('');
  const [kind, setKind] = useState<User['kind']>('human');
  const query = useQuery({ queryKey: ['users'], queryFn: identity.listUsers });
  const me = useQuery({ queryKey: ['whoami'], queryFn: identity.whoami });

  if (query.isLoading) return <Loading label={t('app.states.loading')} />;
  if (query.isError) return <ErrorState error={query.error} onRetry={() => query.refetch()} />;
  const items = query.data ?? [];

  return (
    <section className="space-y-6">
      <header>
        <h1>{t('nav.users')}</h1>
        <p className="mt-2 text-sm text-slate-700 dark:text-slate-300">{t('admin.usersHint')}</p>
      </header>
      {me.data?.admin ? (
        <form
          className="card flex flex-wrap items-end gap-3 p-4"
          onSubmit={(event) => {
            event.preventDefault();
            const wanted = name.trim();
            void act(async () => {
              // The server's PUT would change an existing user instead.
              if (items.some((u) => u.name === wanted)) throw new Error(t('admin.nameTaken'));
              await identity.putUser(wanted, { kind });
            }).then((ok) => ok && setName(''));
          }}
        >
          <input
            className="input min-w-[12rem] flex-1"
            aria-label={t('admin.userName')}
            placeholder={t('admin.userName')}
            required
            value={name}
            onChange={(e) => setName(e.target.value)}
          />
          <select
            className="input w-auto"
            aria-label={t('admin.kind')}
            value={kind}
            onChange={(e) => setKind(e.target.value as User['kind'])}
          >
            <option value="human">{t('admin.human')}</option>
            <option value="service">{t('admin.service')}</option>
          </select>
          <button type="submit" className="btn-primary" disabled={busy}>
            {t('admin.addUser')}
          </button>
        </form>
      ) : null}
      {items.length === 0 ? (
        <EmptyState title={t('admin.noUsers')} />
      ) : (
        <ul className="card rows overflow-hidden">
          {items.map((u) => (
            <Row key={u.name} user={u} me={me.data} />
          ))}
        </ul>
      )}
    </section>
  );
}
