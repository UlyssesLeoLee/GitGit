import { useParams } from 'react-router-dom';
import { useQuery } from '@tanstack/react-query';
import { repos } from '@/api';
import { CopyButton, EmptyState, ErrorState, Loading, RepoHeader } from '@/components';
import { formatUnixMs, shortenSha } from '@/lib/format';
import { useTranslate } from '@/i18n/runtime';

function cloneUrl(name: string): string {
  if (typeof window === 'undefined') return `http://localhost/repos/${name}.git`;
  const { protocol, host } = window.location;
  return `${protocol}//${host}/repos/${encodeURIComponent(name)}.git`;
}

export function RepoDetail() {
  const { name = '' } = useParams<{ name: string }>();
  const t = useTranslate();
  const query = useQuery({
    queryKey: ['repo', name],
    queryFn: () => repos.getRepo(name),
    enabled: name.length > 0,
  });

  if (query.isLoading) return <Loading label={t('app.states.loading')} />;
  if (query.isError) return <ErrorState error={query.error} onRetry={() => query.refetch()} />;
  const repo = query.data;
  if (!repo) return <EmptyState title={t('repo.notFound')} />;

  const url = cloneUrl(repo.name);

  return (
    <section aria-labelledby="repo-title" className="space-y-6">
      <RepoHeader name={repo.name} titleId="repo-title" />
      {repo.path ? (
        <p className="font-mono text-xs text-slate-700 dark:text-slate-300">{repo.path}</p>
      ) : null}

      {/* Clone URL card */}
      <div className="card p-4">
        <h2 className="caption">{t('repo.cloneUrl')}</h2>
        <p className="mt-3 text-xs text-slate-500 dark:text-slate-400">{t('repo.cloneHint')}</p>
        <div className="mt-3 flex flex-col gap-3 sm:flex-row sm:items-center">
          <code className="input flex-1 truncate" aria-label={t('repo.cloneUrl')}>
            {url}
          </code>
          <CopyButton
            text={url}
            label={t('app.actions.copy')}
            copiedLabel={t('app.actions.copied')}
            toastMessage={t('app.actions.copied')}
          />
        </div>
      </div>

      <div className="grid grid-cols-1 items-start gap-6 lg:grid-cols-2">
        {/* Refs */}
        <div className="card p-4">
          <h2 className="caption mb-4">
            {t('repo.refs')} ({repo.refs.length})
          </h2>
          {repo.refs.length === 0 ? (
            <p className="text-sm text-slate-500 dark:text-slate-400">{t('repo.noRefs')}</p>
          ) : (
            <table className="w-full text-sm">
              <thead>
                <tr className="text-left text-xs uppercase tracking-wide text-slate-500 dark:text-slate-400">
                  <th className="py-1 pr-3">{t('repo.refName')}</th>
                  <th className="py-1">{t('repo.refSha')}</th>
                </tr>
              </thead>
              <tbody>
                {repo.refs.map((ref) => (
                  <tr key={ref.name} className="border-t-2 border-slate-200 dark:border-slate-700">
                    <td className="break-all py-2 pr-3 font-mono">{ref.name}</td>
                    <td className="py-1 font-mono text-xs">{shortenSha(ref.sha, 12)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>

        {/* Log */}
        <div className="card p-4">
          <h2 className="caption mb-4">{t('repo.log')}</h2>
          {repo.log.length === 0 ? (
            <p className="text-sm text-slate-500 dark:text-slate-400">{t('repo.noLog')}</p>
          ) : (
            <ol
              className="ml-2 space-y-3 border-l-[3px] border-[color:var(--ink)] pl-5"
              role="list"
            >
              {repo.log.map((entry) => (
                <li
                  key={entry.sha}
                  className="relative flex gap-3 text-sm before:absolute before:-left-[29px] before:top-0.5 before:h-3.5 before:w-3.5 before:rounded-full before:border-[2.5px] before:border-[color:var(--ink)] before:bg-hero-yellow before:content-['']"
                >
                  <code className="shrink-0 font-mono text-xs text-slate-500 dark:text-slate-400">
                    {entry.short_sha}
                  </code>
                  <span className="min-w-0 truncate">{entry.subject}</span>
                </li>
              ))}
            </ol>
          )}
        </div>
      </div>

      <footer className="text-xs text-slate-700 dark:text-slate-300">
        {t('app.common.lastUpdated')}: {formatUnixMs(Date.now())}
      </footer>
    </section>
  );
}
