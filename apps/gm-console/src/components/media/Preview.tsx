import { lazy, Suspense, useState } from 'react';
import type { Blob } from '@/api/files';
import { useTranslate } from '@/i18n/runtime';
import { formatBytes } from '@/lib/format';
import { formatTime, mediaKind } from '@/lib/media';
import { isStored, useMediaUrl, type FileAt } from './useMediaUrl';

export const ModelView = lazy(() => import('./ModelView'));

export function Facts({ items }: { items: (string | null | undefined)[] }) {
  return (
    <p className="mt-2 text-xs text-slate-600 dark:text-slate-300">
      {items.filter(Boolean).join(' · ')}
    </p>
  );
}

export function ImageView({ url, path, blob }: { url: string; path: string; blob: Blob }) {
  const [size, setSize] = useState<string | null>(null);
  return (
    <div>
      <div className="media-stage media-checks grid min-h-40 place-items-center p-3">
        <img
          src={url}
          alt={path}
          className="max-h-[32rem] max-w-full object-contain"
          onLoad={(e) =>
            setSize(`${e.currentTarget.naturalWidth} × ${e.currentTarget.naturalHeight}`)
          }
        />
      </div>
      <Facts items={[size, formatBytes(blob.size)]} />
    </div>
  );
}

function Player({ url, path, blob }: { url: string; path: string; blob: Blob }) {
  const t = useTranslate();
  const [facts, setFacts] = useState<string[]>([]);
  const [failed, setFailed] = useState(false);
  const video = mediaKind(path) === 'video';
  const common = {
    src: url,
    controls: true,
    preload: 'metadata' as const,
    'aria-label': path,
    onError: () => setFailed(true),
  };
  return (
    <div>
      {failed ? <p className="mb-2 text-sm font-bold">{t('files.codec')}</p> : null}
      {video ? (
        <video
          {...common}
          className="media-stage max-h-[32rem] w-full !bg-black"
          onLoadedMetadata={(e) => {
            const v = e.currentTarget;
            setFacts([`${v.videoWidth} × ${v.videoHeight}`, formatTime(v.duration)]);
          }}
        />
      ) : (
        <audio
          {...common}
          className="w-full"
          onLoadedMetadata={(e) => setFacts([formatTime(e.currentTarget.duration)])}
        />
      )}
      <Facts items={[...facts, formatBytes(blob.size)]} />
    </div>
  );
}

/** Show a file, whatever it is. */
export function Preview({
  repo,
  file,
  text,
}: {
  repo: string;
  file: FileAt;
  text?: string | null;
}) {
  const t = useTranslate();
  const { commit, path, blob } = file;
  const { url, error } = useMediaUrl(repo, commit, path);
  if (!isStored(blob)) return <p className="font-bold">{t('files.notStored')}</p>;
  if (error) return <p role="alert">{error.message}</p>;
  if (!url) return <p role="status">{t('app.states.loading')}</p>;
  // Another version starts over instead of showing the old one's facts.
  const key = `${commit}\0${path}`;
  switch (mediaKind(path)) {
    case 'image':
      return <ImageView key={key} url={url} path={path} blob={blob} />;
    case 'video':
    case 'audio':
      return <Player key={key} url={url} path={path} blob={blob} />;
    case 'model':
      return (
        <Suspense fallback={<p role="status">{t('app.states.loading')}</p>}>
          <ModelView key={key} models={[{ url, path }]} />
        </Suspense>
      );
    case 'pdf':
      return (
        <a className="btn-secondary" href={url} target="_blank" rel="noreferrer">
          {t('files.openPdf')}
        </a>
      );
    default:
      if (text != null) {
        return (
          <pre className="max-h-[40rem] overflow-auto whitespace-pre font-mono text-xs">{text}</pre>
        );
      }
      return <p className="text-sm">{t('files.noPreview', [formatBytes(blob.size)])}</p>;
  }
}
