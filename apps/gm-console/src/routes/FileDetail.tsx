import { useState } from 'react';
import { useParams, useSearchParams } from 'react-router-dom';
import { keepPreviousData, useQuery } from '@tanstack/react-query';
import { files } from '@/api';
import type { Version } from '@/api/files';
import { ErrorState, Loading } from '@/components';
import { Compare } from '@/components/media/Compare';
import { LockButton } from '@/components/media/LockButton';
import { Preview } from '@/components/media/Preview';
import { isStored, useMediaUrl, type FileAt } from '@/components/media/useMediaUrl';
import { useTranslate } from '@/i18n/runtime';
import { formatBytes, formatUnixMs, shortenSha } from '@/lib/format';
import { PathTrail } from './Files';

const PAGE = 30;

const fileOf = (v: Version | undefined): FileAt | null =>
  v?.blob ? { commit: v.commit, path: v.path, blob: v.blob } : null;

/** One file: what it is now, every version it had, and two of them compared. */
export function FileDetail() {
  const { name = '' } = useParams<{ name: string }>();
  const [search] = useSearchParams();
  const ref = search.get('ref') ?? '';
  const path = search.get('path') ?? '';
  // Another file starts over, without the versions picked for the last one.
  return <FilePage key={`${name}\0${ref}\0${path}`} repo={name} at={ref} path={path} />;
}

function FilePage({ repo, at, path }: { repo: string; at: string; path: string }) {
  const t = useTranslate();
  const [limit, setLimit] = useState(PAGE);
  const [comparing, setComparing] = useState(false);
  const [picked, setPicked] = useState<{ before?: string; after?: string }>({});
  const file = useQuery({
    queryKey: ['file', repo, at, path],
    queryFn: () => files.getFile(repo, at, path),
  });
  const history = useQuery({
    queryKey: ['versions', repo, at, path, limit],
    queryFn: () => files.listVersions(repo, at, path, limit),
    placeholderData: keepPreviousData,
  });

  const versions = history.data?.versions ?? [];
  const find = (commit?: string) => versions.find((v) => v.commit === commit);
  const after = find(picked.after) ?? versions[0];
  const before = find(picked.before) ?? versions[versions.indexOf(after) + 1];
  const shown: FileAt | null =
    picked.after && picked.after !== versions[0]?.commit ? fileOf(after) : (file.data ?? null);
  const media = useMediaUrl(repo, shown?.commit, shown?.path ?? path);

  if (file.isLoading) return <Loading label={t('app.states.loading')} />;
  if (!file.data) return <ErrorState error={file.error} onRetry={() => void file.refetch()} />;
  const { lock } = file.data;
  const pair = [fileOf(before), fileOf(after)];

  return (
    <section className="space-y-6">
      <header className="flex flex-wrap items-center gap-3">
        <h1 className="sr-only">{path}</h1>
        <PathTrail repo={repo} at={at} path={path} />
        {lock ? <span className="badge-warning">{t('files.lockedBy', [lock.owner])}</span> : null}
        <span className="flex-1" />
        <LockButton repo={repo} path={path} lock={lock} reload="file" />
        {shown && media.url && isStored(shown.blob) ? (
          <a className="btn-primary" href={`${media.url}?download=1`} download>
            {t('files.download')}
          </a>
        ) : null}
      </header>

      <div className="card space-y-4 p-4">
        <div className="flex flex-wrap items-center gap-2">
          {[false, true].map((mode) => (
            <button
              key={String(mode)}
              type="button"
              aria-pressed={mode === comparing}
              disabled={mode && versions.length < 2}
              className={mode === comparing ? 'btn-primary' : 'btn-secondary'}
              onClick={() => setComparing(mode)}
            >
              {t(mode ? 'files.compare' : 'files.preview')}
            </button>
          ))}
          <span className="font-mono text-xs">
            {comparing
              ? `${shortenSha(before?.commit, 8)} → ${shortenSha(after?.commit, 8)}`
              : shown
                ? `${shortenSha(shown.commit, 8)} · ${formatBytes(shown.blob.size)}`
                : ''}
          </span>
          {!comparing && shown?.blob.lfs ? (
            <span className="badge-neutral">{t('files.large')}</span>
          ) : null}
        </div>
        {comparing ? (
          pair[0] && pair[1] ? (
            <Compare repo={repo} before={pair[0]} after={pair[1]} />
          ) : (
            <p>{t('files.deletedVersion')}</p>
          )
        ) : shown ? (
          <Preview
            repo={repo}
            file={shown}
            text={shown === file.data ? file.data.text : undefined}
          />
        ) : (
          <p>{t('files.deletedVersion')}</p>
        )}
      </div>

      <div className="card p-4">
        <h2 className="caption mb-3">{t('files.versions')}</h2>
        {history.isError ? <ErrorState error={history.error} /> : null}
        <div className="overflow-x-auto">
          <table className="w-full text-sm">
            <thead>
              <tr className="text-left text-xs text-slate-500 dark:text-slate-400">
                <th className="p-2">{t('files.before')}</th>
                <th className="p-2">{t('files.after')}</th>
                <th className="p-2">{t('files.change')}</th>
                <th className="p-2">{t('app.common.createdAt')}</th>
                <th className="p-2 text-right">{t('app.common.size')}</th>
              </tr>
            </thead>
            <tbody>
              {versions.map((v, i) => (
                <tr key={v.commit} className="border-t-2 border-slate-200 dark:border-slate-700">
                  {(['before', 'after'] as const).map((side) => (
                    <td key={side} className="p-2">
                      <input
                        type="radio"
                        name={side}
                        aria-label={`${t(`files.${side}`)} ${shortenSha(v.commit, 8)}`}
                        checked={(side === 'before' ? before : after) === v}
                        // What was before is older than what came after.
                        disabled={
                          side === 'before'
                            ? i <= versions.indexOf(after)
                            : Boolean(picked.before) && i >= versions.indexOf(before)
                        }
                        onChange={() => {
                          setPicked({ ...picked, [side]: v.commit });
                          if (side === 'before') setComparing(true);
                        }}
                      />
                    </td>
                  ))}
                  <td className="min-w-48 p-2">
                    <span className="font-bold">{v.subject}</span>
                    <span className="block text-xs text-slate-600 dark:text-slate-300">
                      {v.author} · <code>{shortenSha(v.commit, 8)}</code>
                      {v.path !== path ? ` · ${v.path}` : ''}
                    </span>
                  </td>
                  <td className="whitespace-nowrap p-2 text-xs">{formatUnixMs(v.at)}</td>
                  <td className="whitespace-nowrap p-2 text-right font-mono text-xs">
                    {v.blob ? formatBytes(v.blob.size) : t('files.deleted')}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        {history.data?.more && limit < 200 ? (
          <button
            type="button"
            className="btn-secondary mt-3"
            disabled={history.isFetching}
            onClick={() => setLimit(Math.min(200, limit * 2))}
          >
            {t('files.older')}
          </button>
        ) : null}
      </div>
    </section>
  );
}
