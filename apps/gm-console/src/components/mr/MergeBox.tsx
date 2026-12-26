import { useState } from 'react';
import { projects } from '@/api';
import { useTranslate } from '@/i18n/runtime';
import { useCredentialsStore } from '@/stores/credentials';
import { useMr } from './context';

/** Approvals, what still blocks the merge, and the merge itself. */
export function MergeBox({ onConflicts }: { onConflicts: () => void }) {
  const t = useTranslate();
  const { repo, mr, busy, act } = useMr();
  const me = useCredentialsStore((s) => s.credential?.user);
  const [remove, setRemove] = useState(mr.remove_source_branch);
  const [message, setMessage] = useState<string | null>(null);
  const [squash, setSquash] = useState<string | null>(null);
  const [asking, setAsking] = useState(false);
  const [why, setWhy] = useState('');
  const approved = mr.approvals.some((a) => a.user === me);
  const blocked = (name: string) => mr.checks.some((c) => c.name === name && !c.ok);
  const linear = mr.method !== 'merge' || mr.behind > 0;

  if (mr.state !== 'opened') {
    return (
      <div className="card flex flex-wrap items-center gap-5 p-4 text-sm font-bold">
        {mr.state === 'merged' ? (
          <span className="burst font-comic text-2xl font-black tracking-wider text-ink">
            {t('mr.mergedShout')}
          </span>
        ) : null}
        {mr.state === 'closed'
          ? t('mr.isClosed')
          : mr.merged?.by
            ? t('mr.mergedBy', [mr.merged.by, mr.merged.sha.slice(0, 10)])
            : t('mr.mergedByPush', [mr.target_branch])}
      </div>
    );
  }

  return (
    <div className="card space-y-4 p-4 text-sm">
      <section className="space-y-2" aria-label={t('mr.approvals')}>
        <h2 className="caption">{t('mr.approvals')}</h2>
        {mr.approval_rules.map((rule) => (
          <p key={`${rule.kind}:${rule.name}`} className="flex flex-wrap items-center gap-2">
            <span className={rule.satisfied ? 'badge-success' : 'badge-warning'}>
              {rule.approved_by.length}/{rule.required}
            </span>
            <span className="font-medium">
              {rule.kind === 'code_owner' ? t('mr.codeOwner', [rule.name]) : rule.name}
            </span>
            {rule.auto_approved ? (
              <span className="badge-neutral">{t('mr.autoApproved')}</span>
            ) : null}
            {!rule.satisfied ? (
              <span className="text-xs text-slate-500 dark:text-slate-400">
                {rule.eligible.join(', ')}
              </span>
            ) : null}
          </p>
        ))}
        <p className="text-slate-600 dark:text-slate-300">
          {mr.approvals.length > 0
            ? t('mr.approvedBy', [mr.approvals.map((a) => a.user).join(', ')])
            : t('mr.noApprovals')}
        </p>
        <div className="flex flex-wrap gap-2">
          {approved ? (
            <button
              type="button"
              className="btn-secondary"
              disabled={busy}
              onClick={() => void act(() => projects.unapprove(repo, mr.iid))}
            >
              {t('mr.unapprove')}
            </button>
          ) : mr.can.approve ? (
            <button
              type="button"
              className="btn-secondary"
              disabled={busy}
              onClick={() => void act(() => projects.approve(repo, mr.iid, mr.head_sha))}
            >
              {t('mr.approve')}
            </button>
          ) : null}
          {mr.can.approve && mr.author !== me && !mr.changes_requested.includes(me ?? '') ? (
            <button type="button" className="btn-secondary" onClick={() => setAsking(!asking)}>
              {t('mr.requestChanges')}
            </button>
          ) : null}
        </div>
        {asking ? (
          <form
            className="space-y-2"
            onSubmit={(event) => {
              event.preventDefault();
              void act(() => projects.requestChanges(repo, mr.iid, why)).then((ok) => {
                if (ok) {
                  setAsking(false);
                  setWhy('');
                }
              });
            }}
          >
            <textarea
              className="input"
              rows={3}
              aria-label={t('mr.whatToChange')}
              placeholder={t('mr.whatToChange')}
              value={why}
              onChange={(e) => setWhy(e.target.value)}
            />
            <button type="submit" className="btn-primary px-3 py-1" disabled={busy}>
              {t('mr.requestChanges')}
            </button>
          </form>
        ) : null}
      </section>

      <section
        className="space-y-2 border-t-2 border-dashed border-slate-300 pt-4 dark:border-slate-600"
        aria-label={t('mr.merge')}
      >
        <h2 className="text-lg font-black">{mr.mergeable ? t('mr.ready') : t('mr.notReady')}</h2>
        <ul className="space-y-1">
          {mr.checks
            .filter((c) => !c.ok)
            .map((c) => (
              <li key={c.name}>
                <span aria-hidden="true">✕ </span>
                {t(`mr.check.${c.name}`, [c.detail ?? ''])}
              </li>
            ))}
        </ul>
        <div className="flex flex-wrap gap-2">
          {blocked('no_conflicts') ? (
            <button type="button" className="btn-secondary" onClick={onConflicts}>
              {t('mr.resolveConflicts')}
            </button>
          ) : null}
          {linear && mr.behind > 0 && mr.can.push_to_source && mr.source_exists ? (
            <button
              type="button"
              className="btn-secondary"
              disabled={busy}
              onClick={() => void act(() => projects.rebase(repo, mr.iid), t('mr.rebased'))}
            >
              {t('mr.rebase')}
            </button>
          ) : null}
          {mr.draft && mr.can.edit ? (
            <button
              type="button"
              className="btn-secondary"
              disabled={busy}
              onClick={() =>
                void act(() => projects.updateMergeRequest(repo, mr.iid, { draft: false }))
              }
            >
              {t('mr.markReady')}
            </button>
          ) : null}
        </div>
        {mr.can.merge ? (
          <form
            className="space-y-2"
            onSubmit={(event) => {
              event.preventDefault();
              void act(
                () =>
                  projects.merge(repo, mr.iid, {
                    head_sha: mr.head_sha,
                    remove_source_branch: remove,
                    merge_message: message ?? undefined,
                    squash_message: squash ?? undefined,
                  }),
                t('mr.mergedToast'),
              );
            }}
          >
            <label className="flex items-center gap-2">
              <input
                type="checkbox"
                checked={remove}
                onChange={(e) => setRemove(e.target.checked)}
              />
              {t('mr.removeSource')}
            </label>
            <details>
              <summary className="cursor-pointer text-xs">{t('mr.editMessages')}</summary>
              {mr.method !== 'fast_forward' ? (
                <textarea
                  className="input mt-2 font-mono text-xs"
                  rows={5}
                  aria-label={t('mr.mergeMessage')}
                  value={message ?? mr.merge_message}
                  onChange={(e) => setMessage(e.target.value)}
                />
              ) : null}
              {mr.will_squash ? (
                <textarea
                  className="input mt-2 font-mono text-xs"
                  rows={3}
                  aria-label={t('mr.squashMessage')}
                  value={squash ?? mr.squash_message}
                  onChange={(e) => setSquash(e.target.value)}
                />
              ) : null}
            </details>
            <button type="submit" className="btn-merge text-base" disabled={!mr.mergeable || busy}>
              {mr.will_squash ? t('mr.squashAndMerge', [mr.commits]) : t('mr.merge')}
            </button>
          </form>
        ) : (
          <p className="text-slate-500 dark:text-slate-400">
            {t('mr.cannotMerge', [mr.target_branch])}
          </p>
        )}
      </section>
    </div>
  );
}
