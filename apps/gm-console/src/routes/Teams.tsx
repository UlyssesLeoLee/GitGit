import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { identity } from '@/api';
import { Avatar, EmptyState, ErrorState, Loading } from '@/components';
import { useAction } from '@/lib/useAction';
import { useTranslate } from '@/i18n/runtime';

function TeamCard(props: { name: string; members: string[]; admin: boolean }) {
  const { name, members, admin } = props;
  const t = useTranslate();
  const { busy, act } = useAction('teams');
  const [who, setWho] = useState('');
  return (
    <article className="card space-y-4 p-4" aria-label={name}>
      <header className="flex items-center gap-3">
        <Avatar name={name} />
        <h2 className="min-w-0 flex-1 truncate text-lg font-black">{name}</h2>
        {admin ? (
          <button
            type="button"
            className="btn-danger px-3 py-1"
            aria-label={t('admin.removeNamed', [name])}
            disabled={busy}
            onClick={() => {
              if (window.confirm(t('admin.removeNamed', [name]))) {
                void act(() => identity.removeTeam(name));
              }
            }}
          >
            {t('admin.remove')}
          </button>
        ) : null}
      </header>
      {members.length === 0 ? <p className="text-sm">{t('admin.emptyTeam')}</p> : null}
      <ul className="flex flex-wrap gap-2">
        {members.map((m) => (
          <li key={m} className="badge-neutral gap-1">
            {m}
            {admin ? (
              <button
                type="button"
                className="px-1 font-black"
                aria-label={t('admin.removeNamed', [m])}
                disabled={busy}
                onClick={() => void act(() => identity.setTeamMember(name, m, false))}
              >
                ×
              </button>
            ) : null}
          </li>
        ))}
      </ul>
      {admin ? (
        <form
          className="flex gap-3"
          onSubmit={(event) => {
            event.preventDefault();
            void act(() => identity.setTeamMember(name, who.trim(), true)).then(
              (ok) => ok && setWho(''),
            );
          }}
        >
          <input
            className="input"
            aria-label={t('admin.userName')}
            placeholder={t('admin.userName')}
            required
            value={who}
            onChange={(e) => setWho(e.target.value)}
          />
          <button type="submit" className="btn-secondary shrink-0" disabled={busy}>
            {t('admin.addMember')}
          </button>
        </form>
      ) : null}
    </article>
  );
}

/** Teams, which repositories grant roles to as a whole. */
export function Teams() {
  const t = useTranslate();
  const { busy, act } = useAction('teams');
  const [name, setName] = useState('');
  const query = useQuery({ queryKey: ['teams'], queryFn: identity.listTeams });
  const me = useQuery({ queryKey: ['whoami'], queryFn: identity.whoami });
  const admin = me.data?.admin ?? false;

  if (query.isLoading) return <Loading label={t('app.states.loading')} />;
  if (query.isError) return <ErrorState error={query.error} onRetry={() => query.refetch()} />;
  const items = Object.entries(query.data ?? {});

  return (
    <section className="space-y-6">
      <header>
        <h1>{t('nav.teams')}</h1>
        <p className="mt-2 text-sm text-slate-700 dark:text-slate-300">{t('admin.teamsHint')}</p>
      </header>
      {admin ? (
        <form
          className="card flex flex-wrap gap-3 p-4"
          onSubmit={(event) => {
            event.preventDefault();
            void act(() => identity.addTeam(name.trim())).then((ok) => ok && setName(''));
          }}
        >
          <input
            className="input min-w-[12rem] flex-1"
            aria-label={t('admin.teamName')}
            placeholder={t('admin.teamName')}
            required
            value={name}
            onChange={(e) => setName(e.target.value)}
          />
          <button type="submit" className="btn-primary" disabled={busy}>
            {t('admin.addTeam')}
          </button>
        </form>
      ) : null}
      {items.length === 0 ? <EmptyState title={t('admin.noTeams')} /> : null}
      <div className="grid gap-6 lg:grid-cols-2">
        {items.map(([team, members]) => (
          <TeamCard key={team} name={team} members={members} admin={admin} />
        ))}
      </div>
    </section>
  );
}
