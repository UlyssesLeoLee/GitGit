import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { projects } from '@/api';
import type { ConflictRegion, RegionChoice } from '@/api/projects';
import { ErrorState } from '../ErrorState';
import { Loading } from '../Loading';
import { useTranslate } from '@/i18n/runtime';
import { useMr } from './context';

type Choice = RegionChoice['choice'];

function Region(props: {
  region: ConflictRegion;
  title: string;
  value?: RegionChoice;
  onChange: (value: RegionChoice) => void;
}) {
  const { region, title, value, onChange } = props;
  const t = useTranslate();
  const { mr } = useMr();
  const options: { choice: Choice; label: string; text: string | null }[] = [
    { choice: 'ours', label: mr.source_branch, text: region.ours },
    { choice: 'theirs', label: mr.target_branch, text: region.theirs },
    { choice: 'both', label: t('mr.keepBoth'), text: region.both },
    { choice: 'custom', label: t('mr.writeOwn'), text: '' },
  ];
  return (
    <fieldset className="space-y-2 border-t border-slate-200 pt-3 dark:border-slate-800">
      <legend className="font-mono text-xs text-slate-500 dark:text-slate-400">
        {title} · {region.scope}
      </legend>
      {options
        .filter((o) => o.text !== null)
        .map((o) => (
          <label key={o.choice} className="block text-sm">
            <span className="flex items-center gap-2">
              <input
                type="radio"
                name={title}
                checked={value?.choice === o.choice}
                onChange={() =>
                  onChange(
                    o.choice === 'custom'
                      ? { choice: 'custom', text: region.ours + region.theirs }
                      : { choice: o.choice },
                  )
                }
              />
              {o.label}
            </span>
            {o.choice === 'custom' ? null : (
              <pre className="ml-6 mt-1 overflow-x-auto rounded bg-slate-50 p-2 text-xs dark:bg-slate-800/60">
                {o.text || t('mr.noLines')}
              </pre>
            )}
          </label>
        ))}
      {value?.choice === 'custom' ? (
        <textarea
          className="input ml-6 w-auto min-w-[60%] font-mono text-xs"
          aria-label={t('mr.writeOwn')}
          rows={6}
          value={value.text}
          onChange={(e) => onChange({ choice: 'custom', text: e.target.value })}
        />
      ) : null}
    </fieldset>
  );
}

/** Answer every conflict, then commit the merge to the source branch. */
export function ConflictPanel() {
  const t = useTranslate();
  const { repo, mr, busy, act } = useMr();
  const [answers, setAnswers] = useState<Record<string, RegionChoice>>({});
  const query = useQuery({
    queryKey: ['mr-conflicts', repo, mr.iid, mr.head_sha, mr.target_sha],
    queryFn: () => projects.getConflicts(repo, mr.iid),
  });
  if (query.isLoading) return <Loading label={t('app.states.loading')} />;
  if (query.isError) return <ErrorState error={query.error} onRetry={() => query.refetch()} />;
  const data = query.data;
  if (!data) return null;

  const key = (path: string, i: number) => `${data.head_sha}:${data.target_sha}:${path}#${i + 1}`;
  const blocked = data.files.some((f) => f.reason);
  const complete = data.files.every((f) => f.regions.every((_, i) => answers[key(f.path, i)]));

  return (
    <div className="space-y-4">
      {blocked ? (
        <div className="card space-y-2 p-4 text-sm">
          <p>{t('mr.resolveLocally')}</p>
          <pre className="overflow-x-auto rounded bg-slate-50 p-2 text-xs dark:bg-slate-800/60">
            {`git fetch origin\ngit checkout ${mr.source_branch}\ngit merge origin/${mr.target_branch}\ngit push`}
          </pre>
        </div>
      ) : null}
      {data.files.map((file) => (
        <section key={file.path} className="card space-y-3 p-4" aria-label={file.path}>
          <h3 className="font-mono text-sm font-semibold">{file.path}</h3>
          {file.reason ? (
            <p className="text-sm text-amber-700 dark:text-amber-400">{file.reason}</p>
          ) : (
            file.regions.map((region, i) => (
              <Region
                key={key(file.path, i)}
                region={region}
                title={`${file.path} #${i + 1}`}
                value={answers[key(file.path, i)]}
                onChange={(v) => setAnswers((a) => ({ ...a, [key(file.path, i)]: v }))}
              />
            ))
          )}
        </section>
      ))}
      {!blocked && mr.can.push_to_source ? (
        <button
          type="button"
          className="btn-primary"
          disabled={!complete || busy}
          onClick={() =>
            void act(
              () =>
                projects.resolveConflicts(repo, mr.iid, {
                  head_sha: data.head_sha,
                  target_sha: data.target_sha,
                  files: data.files.map((f) => ({
                    path: f.path,
                    regions: f.regions.map((_, i) => answers[key(f.path, i)] as RegionChoice),
                  })),
                }),
              t('mr.conflictsResolved'),
            )
          }
        >
          {t('mr.commitResolution', [mr.source_branch])}
        </button>
      ) : null}
    </div>
  );
}
