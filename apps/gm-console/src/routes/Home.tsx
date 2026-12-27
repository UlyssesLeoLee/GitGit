import { useState, type FormEvent } from 'react';
import { Link } from 'react-router-dom';
import { useQuery } from '@tanstack/react-query';
import { identity, repos } from '@/api';
import { VISIBILITIES, type Visibility } from '@/api/identity';
import { Avatar, EmptyState, ErrorState, Loading } from '@/components';
import { shortenSha } from '@/lib/format';
import { useAction } from '@/lib/useAction';
import { useTranslate } from '@/i18n/runtime';

function CreateForm({ onDone }: { onDone: () => void }) {
  const t = useTranslate();
  const { busy, act } = useAction('repos');
  const [name, setName] = useState('');
  const [visibility, setVisibility] = useState<Visibility>('private');
  async function submit(event: FormEvent): Promise<void> {
    event.preventDefault();
    if (await act(() => identity.createRepo(name, visibility))) onDone();
  }
  return (
    <form className="card flex flex-wrap items-end gap-3 p-4" onSubmit={submit}>
      <label className="min-w-[12rem] flex-1 text-sm font-bold">
        {t('home.name')}
        <input
          className="input mt-1"
          required
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
      </label>
      <label className="text-sm font-bold">
        {t('home.visibility')}
        <select
          className="input mt-1"
          value={visibility}
          onChange={(e) => setVisibility(e.target.value as Visibility)}
        >
          {VISIBILITIES.map((v) => (
            <option key={v} value={v}>
              {t(`home.visibilities.${v}`)}
            </option>
          ))}
        </select>
      </label>
      <button type="submit" className="btn-primary" disabled={busy}>
        {t('home.create')}
      </button>
      <button type="button" className="btn-secondary" onClick={onDone}>
        {t('app.actions.cancel')}
      </button>
    </form>
  );
}

export function Home() {
  const t = useTranslate();
  const [creating, setCreating] = useState(false);
  const [filter, setFilter] = useState('');
  const query = useQuery({ queryKey: ['repos'], queryFn: repos.listRepos });

  if (query.isLoading) return <Loading label={t('app.states.loading')} />;
  if (query.isError) return <ErrorState error={query.error} onRetry={() => query.refetch()} />;
  const items = query.data ?? [];
  const create = creating ? (
    <CreateForm onDone={() => setCreating(false)} />
  ) : (
    <button type="button" className="btn-primary" onClick={() => setCreating(true)}>
      {t('home.new')}
    </button>
  );
  if (items.length === 0) {
    return (
      <EmptyState title={t('home.title')} description={t('home.description')} action={create} />
    );
  }
  const wanted = filter.trim().toLowerCase();
  const shown = items.filter((r) => r.name.toLowerCase().includes(wanted));

  return (
    <section aria-labelledby="home-title" className="space-y-6">
      <header className="flex flex-wrap items-end gap-4">
        <div className="min-w-0 flex-1">
          <h1 id="home-title">{t('home.title')}</h1>
          <p className="mt-2 text-sm text-slate-700 dark:text-slate-300">{t('home.description')}</p>
        </div>
        {creating ? null : create}
      </header>
      {creating ? create : null}
      <div className="flex flex-wrap items-center gap-3">
        <input
          type="search"
          className="input max-w-sm"
          aria-label={t('home.filter')}
          placeholder={t('home.filter')}
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
        />
        <span className="badge-neutral">{t('home.repoCount', [items.length])}</span>
      </div>
      <ul className="card rows overflow-hidden" role="list" aria-label={t('home.title')}>
        {shown.map((r) => (
          <li key={r.name} className="flex items-center gap-4">
            <Avatar name={r.name} size={46} />
            <div className="min-w-0 flex-1">
              <h2 className="truncate text-base font-black">
                <Link to={`/repos/${encodeURIComponent(r.name)}`} className="hover:underline">
                  {r.name}
                </Link>
              </h2>
              {r.path ? (
                <p className="truncate font-mono text-xs text-slate-600 dark:text-slate-300">
                  {r.path}
                </p>
              ) : null}
            </div>
            <p className="hidden min-w-0 items-center gap-2 font-mono text-xs sm:flex">
              <span className="truncate">{r.head_ref ?? '—'}</span>
              {r.head_sha ? <span className="badge-info">{shortenSha(r.head_sha)}</span> : null}
            </p>
            <span className="badge-neutral">{r.ref_count} refs</span>
          </li>
        ))}
      </ul>
      {shown.length === 0 ? <p className="text-sm font-bold">{t('home.noMatch')}</p> : null}
    </section>
  );
}
