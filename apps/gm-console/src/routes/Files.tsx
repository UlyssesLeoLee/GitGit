import { Link, useParams, useSearchParams } from 'react-router-dom';
import { useQuery } from '@tanstack/react-query';
import { files, projects } from '@/api';
import type { Entry } from '@/api/files';
import { EmptyState, ErrorState, Icon, Loading } from '@/components';
import type { IconName } from '@/components/Icon';
import { useTranslate } from '@/i18n/runtime';
import { formatBytes } from '@/lib/format';
import { fileLink, filesLink } from '@/lib/fileLinks';
import { mediaKind } from '@/lib/media';

/** The directories above a path, each a link; the last part is where we are. */
export function PathTrail({ repo, at, path }: { repo: string; at: string; path: string }) {
  const parts = path ? path.split('/') : [];
  return (
    <nav aria-label="Path" className="min-w-0 break-words font-mono text-sm font-bold">
      <Link to={filesLink(repo, at, '')} className="link">
        {repo}
      </Link>
      {parts.map((part, i) => {
        const to = parts.slice(0, i + 1).join('/');
        return (
          <span key={to}>
            {' / '}
            {i < parts.length - 1 ? (
              <Link to={filesLink(repo, at, to)} className="link">
                {part}
              </Link>
            ) : (
              part
            )}
          </span>
        );
      })}
    </nav>
  );
}

function iconOf(entry: Entry): IconName {
  if (entry.kind === 'dir') return 'folder';
  if (entry.kind === 'submodule') return 'repos';
  const kind = mediaKind(entry.name);
  return kind === 'other' || kind === 'pdf' ? 'file' : kind;
}

export function Files() {
  const { name = '' } = useParams<{ name: string }>();
  const [search, setSearch] = useSearchParams();
  const t = useTranslate();
  const ref = search.get('ref') ?? '';
  const path = search.get('path') ?? '';
  const branches = useQuery({
    queryKey: ['branches', name],
    queryFn: () => projects.listBranches(name),
  });
  const query = useQuery({
    queryKey: ['tree', name, ref, path],
    queryFn: () => files.listTree(name, ref, path),
  });

  const names = branches.data?.map((b) => b.name) ?? [];
  const current = ref || (branches.data?.find((b) => b.default)?.name ?? '');
  // A commit or a tag from a link is not among the branches.
  const options = current && !names.includes(current) ? [current, ...names] : names;

  return (
    <section className="space-y-4">
      <h1>{t('nav.files')}</h1>
      <div className="flex flex-wrap items-center gap-3">
        {options.length > 0 ? (
          <select
            className="input w-auto max-w-60"
            aria-label={t('files.branch')}
            value={current}
            onChange={(e) => setSearch({ ref: e.target.value, path })}
          >
            {options.map((o) => (
              <option key={o}>{o}</option>
            ))}
          </select>
        ) : null}
        <PathTrail repo={name} at={ref} path={path} />
      </div>
      {query.isLoading ? <Loading label={t('app.states.loading')} /> : null}
      {query.isError ? (
        <ErrorState error={query.error} onRetry={() => void query.refetch()} />
      ) : null}
      {query.data?.entries.length === 0 ? (
        <EmptyState title={t(query.data.commit ? 'files.emptyFolder' : 'files.emptyRepo')} />
      ) : null}
      {query.data?.entries.length ? (
        <div className="card overflow-hidden">
          <table className="w-full text-sm">
            <thead className="sr-only">
              <tr>
                <th>{t('files.name')}</th>
                <th>{t('files.kind')}</th>
                <th>{t('app.common.size')}</th>
              </tr>
            </thead>
            <tbody>
              {query.data.entries.map((entry) => (
                <tr
                  key={entry.path}
                  className="border-t-2 border-slate-200 first:border-t-0 dark:border-slate-700"
                >
                  <td className="w-full p-3">
                    <span className="flex min-w-0 items-center gap-2">
                      <Icon name={iconOf(entry)} />
                      {entry.kind === 'submodule' ? (
                        <span className="break-all">{entry.name}</span>
                      ) : (
                        <Link
                          className="link break-all"
                          to={(entry.kind === 'dir' ? filesLink : fileLink)(name, ref, entry.path)}
                        >
                          {entry.name}
                        </Link>
                      )}
                    </span>
                  </td>
                  <td className="p-3">
                    <span className="flex flex-wrap justify-end gap-2">
                      {entry.locked_by ? (
                        <span className="badge-warning">
                          {t('files.lockedBy', [entry.locked_by])}
                        </span>
                      ) : null}
                      {entry.blob?.lfs ? (
                        <span className={entry.blob.lfs.stored ? 'badge-neutral' : 'badge-danger'}>
                          {t(entry.blob.lfs.stored ? 'files.large' : 'files.missing')}
                        </span>
                      ) : null}
                    </span>
                  </td>
                  <td className="whitespace-nowrap p-3 text-right font-mono text-xs">
                    {entry.blob ? formatBytes(entry.blob.size) : ''}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : null}
    </section>
  );
}
