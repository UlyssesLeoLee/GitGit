import { Link, useParams } from 'react-router-dom';
import { useQuery } from '@tanstack/react-query';
import { files } from '@/api';
import { CopyButton, ErrorState, Loading } from '@/components';
import { LockButton } from '@/components/media/LockButton';
import { useTranslate } from '@/i18n/runtime';
import { fileLink } from '@/lib/fileLinks';
import { formatBytes, formatUnixMs } from '@/lib/format';

/** What to keep out of git itself. `lockable` makes a file read-only until
 *  it is locked, for formats nobody can merge. */
const TRACK = [
  'git lfs install',
  'git lfs track "*.mp4" "*.mov" "*.webm" "*.mkv" "*.wav" "*.mp3"',
  'git lfs track --lockable "*.blend" "*.fbx" "*.glb" "*.obj" "*.stl" "*.max" "*.psd"',
  'git add .gitattributes',
].join('\n');

export function LargeFiles() {
  const { name = '' } = useParams<{ name: string }>();
  const t = useTranslate();
  const query = useQuery({
    queryKey: ['large-files', name],
    queryFn: () => files.getLargeFiles(name),
  });
  if (query.isLoading) return <Loading label={t('app.states.loading')} />;
  const data = query.data;
  if (!data) return <ErrorState error={query.error} onRetry={() => void query.refetch()} />;
  return (
    <section className="space-y-6">
      <h1>{t('nav.largeFiles')}</h1>
      {data.enabled ? null : <p className="card p-4 font-bold">{t('files.turnedOff')}</p>}
      <dl className="grid gap-4 sm:grid-cols-3">
        {(
          [
            ['files.stored', data.objects.toLocaleString()],
            ['files.used', formatBytes(data.bytes)],
            [
              'files.limit',
              data.max_file_size_mb
                ? formatBytes(data.max_file_size_mb * 1024 * 1024)
                : t('files.noLimit'),
            ],
          ] as const
        ).map(([label, value]) => (
          <div key={label} className="card p-4">
            <dt className="text-xs font-bold">{t(label)}</dt>
            <dd className="mt-1 text-2xl font-black">{value}</dd>
          </div>
        ))}
      </dl>
      <div className="card space-y-3 p-4">
        <h2 className="caption">{t('files.howTo')}</h2>
        <p className="text-sm">{t('files.howToHint')}</p>
        <pre className="input overflow-x-auto font-mono text-xs">{TRACK}</pre>
        <CopyButton
          text={TRACK}
          label={t('app.actions.copy')}
          copiedLabel={t('app.actions.copied')}
        />
      </div>
      <div className="card p-4">
        <h2 className="caption mb-3">{t('files.locks')}</h2>
        {data.locks.length === 0 ? <p className="text-sm">{t('files.noLocks')}</p> : null}
        <ul className="divide-y-2 divide-slate-200 dark:divide-slate-700">
          {data.locks.map((lock) => (
            <li key={lock.id} className="flex flex-wrap items-center gap-3 py-2">
              <Link
                className="link min-w-0 flex-1 break-all font-mono text-sm"
                to={fileLink(name, '', lock.path)}
              >
                {lock.path}
              </Link>
              <span className="text-xs">
                {lock.owner} · {formatUnixMs(lock.locked_at)}
              </span>
              <LockButton repo={name} path={lock.path} lock={lock} reload="large-files" />
            </li>
          ))}
        </ul>
      </div>
    </section>
  );
}
