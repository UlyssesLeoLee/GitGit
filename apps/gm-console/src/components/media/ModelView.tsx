import { useEffect, useMemo, useRef, useState } from 'react';
import { useTranslate } from '@/i18n/runtime';
import { ModelScene, SharedCamera, type ModelStats } from './scene';

function ModelCanvas(props: {
  url: string;
  path: string;
  camera: SharedCamera;
  wireframe: boolean;
  animate: boolean;
  onStats: (stats: ModelStats) => void;
}) {
  const { url, path, camera, wireframe, animate, onStats } = props;
  const t = useTranslate();
  const host = useRef<HTMLDivElement>(null);
  const scene = useRef<ModelScene | null>(null);
  const [state, setState] = useState<'loading' | 'ready' | 'failed'>('loading');

  useEffect(() => {
    if (!host.current) return;
    let current = true;
    setState('loading');
    let view: ModelScene;
    try {
      view = new ModelScene(host.current, camera);
    } catch {
      // No WebGL here.
      setState('failed');
      return;
    }
    scene.current = view;
    view.show(url, path).then(
      (stats) => {
        if (!current) return;
        onStats(stats);
        setState('ready');
      },
      () => current && setState('failed'),
    );
    return () => {
      current = false;
      scene.current = null;
      view.close();
    };
  }, [url, path, camera, onStats]);

  useEffect(() => {
    if (state === 'ready') scene.current?.wireframe(wireframe);
  }, [state, wireframe]);
  useEffect(() => {
    if (state === 'ready') scene.current?.animate(animate);
  }, [state, animate]);

  return (
    <div className="media-stage relative h-[26rem]">
      <div
        ref={host}
        role="img"
        aria-label={t('files.modelOf', [path])}
        className="absolute inset-0 cursor-grab active:cursor-grabbing"
      />
      {state !== 'ready' ? (
        <p role="status" className="absolute inset-0 grid place-items-center p-4 text-sm font-bold">
          {t(state === 'loading' ? 'app.states.loading' : 'files.cannotShow')}
        </p>
      ) : null}
    </div>
  );
}

const number = (n: number) => n.toLocaleString();
const ROWS: [string, (s: ModelStats) => string][] = [
  ['triangles', (s) => number(s.triangles)],
  ['vertices', (s) => number(s.vertices)],
  ['meshes', (s) => number(s.meshes)],
  ['materials', (s) => number(s.materials)],
  ['dimensions', (s) => s.size.map((n) => Number(n.toPrecision(4))).join(' × ')],
  ['animations', (s) => number(s.animations)],
];

/** One model, or two versions of it seen by the same camera. */
export default function ModelView({
  models,
}: {
  models: { url: string; path: string; label?: string }[];
}) {
  const t = useTranslate();
  const camera = useMemo(() => new SharedCamera(), []);
  const [wireframe, setWireframe] = useState(false);
  const [animate, setAnimate] = useState(false);
  const [stats, setStats] = useState<Record<number, ModelStats>>({});
  const report = useMemo(
    () => models.map((_, i) => (s: ModelStats) => setStats((all) => ({ ...all, [i]: s }))),
    // One reporter per place; which model is there does not matter to it.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [models.length],
  );
  const known = models.map((_, i) => stats[i]);
  return (
    <div className="space-y-3">
      <div className={models.length > 1 ? 'grid gap-3 md:grid-cols-2' : ''}>
        {models.map((m, i) => (
          <figure key={i} className="min-w-0">
            {m.label ? <figcaption className="caption mb-2">{m.label}</figcaption> : null}
            <ModelCanvas
              url={m.url}
              path={m.path}
              camera={camera}
              wireframe={wireframe}
              animate={animate}
              onStats={report[i]}
            />
          </figure>
        ))}
      </div>
      <div className="flex flex-wrap items-center gap-3 text-sm">
        <button type="button" className="btn-secondary" onClick={() => camera.reset()}>
          {t('files.resetView')}
        </button>
        <label className="flex items-center gap-2">
          <input
            type="checkbox"
            checked={wireframe}
            onChange={(e) => setWireframe(e.target.checked)}
          />
          {t('files.wireframe')}
        </label>
        {known.some((s) => s && s.animations > 0) ? (
          <label className="flex items-center gap-2">
            <input
              type="checkbox"
              checked={animate}
              onChange={(e) => setAnimate(e.target.checked)}
            />
            {t('files.playAnimation')}
          </label>
        ) : null}
        <span className="text-xs text-slate-500 dark:text-slate-400">{t('files.modelHint')}</span>
      </div>
      {known.some(Boolean) ? (
        <table className="w-full text-sm">
          <tbody>
            {ROWS.map(([key, show]) => {
              const cells = known.map((s) => (s ? show(s) : '—'));
              const changed = known.every(Boolean) && new Set(cells).size > 1;
              return (
                <tr key={key} className="border-t-2 border-slate-200 dark:border-slate-700">
                  <th className="py-1 pr-3 text-left font-bold">{t(`files.model.${key}`)}</th>
                  {cells.map((c, i) => (
                    <td
                      key={i}
                      className={
                        changed ? 'py-1 font-bold text-brand-600 dark:text-brand-200' : 'py-1'
                      }
                    >
                      {c}
                    </td>
                  ))}
                </tr>
              );
            })}
          </tbody>
        </table>
      ) : null}
    </div>
  );
}
