import { Suspense, useCallback, useEffect, useRef, useState } from 'react';
import clsx from 'clsx';
import { useTranslate } from '@/i18n/runtime';
import { formatBytes } from '@/lib/format';
import { formatTime, mediaKind } from '@/lib/media';
import { Facts, ImageView, ModelView, Preview } from './Preview';
import { isStored, useMediaUrl, type FileAt } from './useMediaUrl';

interface Pair {
  before: { url: string; file: FileAt };
  after: { url: string; file: FileAt };
}

const IMAGE_MODES = ['side', 'swipe', 'onion', 'difference'] as const;

function Images({ before, after }: Pair) {
  const t = useTranslate();
  const [mode, setMode] = useState<(typeof IMAGE_MODES)[number]>('side');
  const [position, setPosition] = useState(50);
  const layer = 'absolute inset-0 h-full w-full object-contain';
  return (
    <div className="space-y-3">
      <div role="group" aria-label={t('files.howToCompare')} className="flex flex-wrap gap-2">
        {IMAGE_MODES.map((m) => (
          <button
            key={m}
            type="button"
            aria-pressed={m === mode}
            className={m === mode ? 'btn-primary' : 'btn-secondary'}
            onClick={() => setMode(m)}
          >
            {t(`files.mode.${m}`)}
          </button>
        ))}
      </div>
      {mode === 'side' ? (
        <div className="grid gap-3 md:grid-cols-2">
          {[before, after].map((side, i) => (
            <figure key={i} className="min-w-0">
              <figcaption className="caption mb-2">
                {t(i ? 'files.after' : 'files.before')}
              </figcaption>
              <ImageView url={side.url} path={side.file.path} blob={side.file.blob} />
            </figure>
          ))}
        </div>
      ) : (
        <>
          <div
            className={clsx(
              'media-stage relative h-[28rem] overflow-hidden',
              mode === 'difference' ? '!bg-black' : 'media-checks',
            )}
          >
            <img src={before.url} alt={t('files.before')} className={layer} />
            <img
              src={after.url}
              alt={t('files.after')}
              className={layer}
              style={
                mode === 'swipe'
                  ? { clipPath: `inset(0 0 0 ${position}%)` }
                  : mode === 'onion'
                    ? { opacity: position / 100 }
                    : { mixBlendMode: 'difference' }
              }
            />
          </div>
          {mode === 'difference' ? (
            <p className="text-xs">{t('files.differenceHint')}</p>
          ) : (
            <input
              type="range"
              className="w-full"
              aria-label={t(`files.mode.${mode}`)}
              value={position}
              onChange={(e) => setPosition(Number(e.target.value))}
            />
          )}
        </>
      )}
    </div>
  );
}

/** Two films on one set of controls. */
function Videos({ before, after }: Pair) {
  const t = useTranslate();
  const first = useRef<HTMLVideoElement>(null);
  const second = useRef<HTMLVideoElement>(null);
  const [playing, setPlaying] = useState(false);
  const [time, setTime] = useState(0);
  const [facts, setFacts] = useState<Record<number, { size: string; length: number }>>({});
  const both = useCallback(
    () => [first.current, second.current].filter((v): v is HTMLVideoElement => v !== null),
    [],
  );
  const length = Math.max(0, ...Object.values(facts).map((f) => f.length));

  const seek = (to: number) => {
    const at = Math.min(Math.max(to, 0), length);
    setTime(at);
    both().forEach((v) => {
      v.currentTime = Math.min(at, Number.isFinite(v.duration) ? v.duration : at);
    });
  };
  const pause = () => {
    both().forEach((v) => v.pause());
    setPlaying(false);
  };
  const play = () => {
    if (time >= length) seek(0);
    both().forEach((v) => void v.play()?.catch(() => setPlaying(false)));
    setPlaying(true);
  };

  useEffect(() => {
    if (!playing) return;
    const timer = setInterval(() => {
      const [lead, ...rest] = both().sort((a, b) => b.duration - a.duration);
      if (!lead) return;
      setTime(lead.currentTime);
      if (lead.ended) setPlaying(false);
      // Players drift apart; a jump is only worth it once it can be seen.
      rest.forEach((v) => {
        if (!v.ended && Math.abs(v.currentTime - lead.currentTime) > 0.12) {
          v.currentTime = Math.min(lead.currentTime, v.duration);
        }
      });
    }, 200);
    return () => clearInterval(timer);
  }, [playing, both]);

  return (
    <div className="space-y-3">
      <div className="grid gap-3 md:grid-cols-2">
        {[before, after].map((side, i) => (
          <figure key={i} className="min-w-0">
            <figcaption className="caption mb-2">
              {t(i ? 'files.after' : 'files.before')}
            </figcaption>
            <video
              ref={i ? second : first}
              src={side.url}
              muted={i === 0}
              preload="auto"
              playsInline
              aria-label={t(i ? 'files.after' : 'files.before')}
              className="media-stage max-h-96 w-full !bg-black"
              onLoadedMetadata={(e) => {
                const v = e.currentTarget;
                const size = `${v.videoWidth} × ${v.videoHeight}`;
                setFacts((f) => ({ ...f, [i]: { size, length: v.duration } }));
              }}
            />
            <Facts
              items={[
                facts[i]?.size,
                facts[i] && formatTime(facts[i].length),
                formatBytes(side.file.blob.size),
              ]}
            />
          </figure>
        ))}
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <button type="button" className="btn-primary" onClick={playing ? pause : play}>
          {t(playing ? 'files.pause' : 'files.play')}
        </button>
        {[-1, 1].map((step) => (
          <button
            key={step}
            type="button"
            className="btn-secondary"
            onClick={() => {
              pause();
              seek(time + step / 30);
            }}
          >
            {t(step < 0 ? 'files.stepBack' : 'files.stepForward')}
          </button>
        ))}
        <input
          type="range"
          min={0}
          max={length || 1}
          step={0.01}
          value={time}
          aria-label={t('files.position')}
          className="min-w-40 flex-1"
          onChange={(e) => seek(Number(e.target.value))}
        />
        <output className="font-mono text-xs">
          {formatTime(time)} / {formatTime(length)}
        </output>
      </div>
      <p className="text-xs text-slate-500 dark:text-slate-400">{t('files.videoHint')}</p>
    </div>
  );
}

/** Two versions of one file. */
export function Compare({ repo, before, after }: { repo: string; before: FileAt; after: FileAt }) {
  const t = useTranslate();
  const a = useMediaUrl(repo, before.commit, before.path);
  const b = useMediaUrl(repo, after.commit, after.path);
  const same = before.blob.id === after.blob.id;
  const grown = after.blob.size - before.blob.size;
  const summary = (
    <p className="text-sm font-bold">
      {same
        ? t('files.sameContent')
        : `${formatBytes(before.blob.size)} → ${formatBytes(after.blob.size)} (${
            grown < 0 ? '−' : '+'
          }${formatBytes(Math.abs(grown))})`}
    </p>
  );
  const error = a.error ?? b.error;
  let body = null;
  if (error) {
    body = <p role="alert">{error.message}</p>;
  } else if (!isStored(before.blob) || !isStored(after.blob)) {
    body = <p>{t('files.notStored')}</p>;
  } else if (!a.url || !b.url) {
    body = <p role="status">{t('app.states.loading')}</p>;
  } else {
    const pair = { before: { url: a.url, file: before }, after: { url: b.url, file: after } };
    const key = `${a.url}\0${b.url}`;
    // A renamed file may have changed its format too.
    const kinds = [mediaKind(before.path), mediaKind(after.path)];
    if (kinds[0] === 'image' && kinds[1] === 'image') body = <Images key={key} {...pair} />;
    else if (kinds[0] === 'video' && kinds[1] === 'video') body = <Videos key={key} {...pair} />;
    else if (kinds[0] === 'model' && kinds[1] === 'model') {
      body = (
        <Suspense fallback={<p role="status">{t('app.states.loading')}</p>}>
          <ModelView
            key={key}
            models={[
              { url: a.url, path: before.path, label: t('files.before') },
              { url: b.url, path: after.path, label: t('files.after') },
            ]}
          />
        </Suspense>
      );
    } else {
      body = (
        <div className="grid gap-3 md:grid-cols-2">
          {[before, after].map((file, i) => (
            <figure key={i} className="min-w-0">
              <figcaption className="caption mb-2">
                {t(i ? 'files.after' : 'files.before')}
              </figcaption>
              <Preview repo={repo} file={file} />
            </figure>
          ))}
        </div>
      );
    }
  }
  return (
    <div className="space-y-3">
      {summary}
      {body}
    </div>
  );
}
