import { useState } from 'react';
import { useParams } from 'react-router-dom';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { projects } from '@/api';
import type { MergeRequest } from '@/api/projects';
import { Avatar, ErrorState, Loading } from '@/components';
import { CommentForm } from '@/components/mr/CommentForm';
import { ConflictPanel } from '@/components/mr/ConflictPanel';
import { DiffView } from '@/components/mr/DiffView';
import { MergeBox } from '@/components/mr/MergeBox';
import { StateBadge } from '@/components/mr/StateBadge';
import { ThreadCard } from '@/components/mr/ThreadCard';
import { MrContext, useMr } from '@/components/mr/context';
import { useTranslate } from '@/i18n/runtime';
import { formatUnixMs } from '@/lib/format';
import { splitNames } from '@/lib/names';
import { useToastsStore } from '@/stores/toasts';

type Tab = 'overview' | 'changes' | 'commits' | 'conflicts';

function EditForm({ onDone }: { onDone: () => void }) {
  const t = useTranslate();
  const { repo, mr, busy, act } = useMr();
  const [title, setTitle] = useState(mr.title);
  const [description, setDescription] = useState(mr.description);
  const [target, setTarget] = useState(mr.target_branch);
  const [reviewers, setReviewers] = useState(mr.reviewers.join(', '));
  const [draft, setDraft] = useState(mr.draft);
  const field = (label: string, value: string, set: (v: string) => void) => (
    <label className="block text-sm">
      {label}
      <input className="input mt-1" value={value} onChange={(e) => set(e.target.value)} />
    </label>
  );
  return (
    <form
      className="card space-y-3 p-4"
      onSubmit={(event) => {
        event.preventDefault();
        const branches = mr.state === 'merged' ? {} : { target_branch: target, draft };
        void act(() =>
          projects.updateMergeRequest(repo, mr.iid, {
            title,
            description,
            reviewers: splitNames(reviewers),
            ...branches,
          }),
        ).then((ok) => ok && onDone());
      }}
    >
      {field(t('mr.title'), title, setTitle)}
      <label className="block text-sm">
        {t('mr.description')}
        <textarea
          className="input mt-1"
          rows={6}
          value={description}
          onChange={(e) => setDescription(e.target.value)}
        />
      </label>
      {field(t('mr.reviewers'), reviewers, setReviewers)}
      {mr.state !== 'merged' ? (
        <>
          {field(t('mr.target'), target, setTarget)}
          <label className="flex items-center gap-2 text-sm">
            <input type="checkbox" checked={draft} onChange={(e) => setDraft(e.target.checked)} />
            {t('mr.asDraft')}
          </label>
        </>
      ) : null}
      <div className="flex gap-2">
        <button type="submit" className="btn-primary" disabled={busy || !title.trim()}>
          {t('app.actions.save')}
        </button>
        <button type="button" className="btn-secondary" onClick={onDone}>
          {t('app.actions.cancel')}
        </button>
      </div>
    </form>
  );
}

function Overview({ onConflicts }: { onConflicts: () => void }) {
  const t = useTranslate();
  const { repo, mr, act } = useMr();
  const [resolvable, setResolvable] = useState(false);
  return (
    <div className="grid gap-6 lg:grid-cols-[minmax(0,1fr)_18rem]">
      <div className="space-y-6">
        <p className="card whitespace-pre-wrap break-words p-4 text-sm">
          {mr.description || t('mr.noDescription')}
        </p>
        <MergeBox onConflicts={onConflicts} />
        {mr.threads.map((thread) => (
          <ThreadCard key={thread.id} thread={thread} showPosition />
        ))}
        <div className="card px-3">
          <CommentForm
            submitLabel={t('mr.addComment')}
            onSubmit={(body) => act(() => projects.addThread(repo, mr.iid, { body, resolvable }))}
          >
            <label className="flex items-center gap-2 text-sm">
              <input
                type="checkbox"
                checked={resolvable}
                onChange={(e) => setResolvable(e.target.checked)}
              />
              {t('mr.startThread')}
            </label>
          </CommentForm>
        </div>
      </div>
      <aside className="space-y-6">
        <div className="card space-y-3 p-4 text-sm">
          <h2 className="caption">{t('mr.reviewers')}</h2>
          {mr.reviewers.length === 0 ? <p>{t('mr.nobody')}</p> : null}
          {mr.reviewers.map((r) => (
            <p key={r} className="flex items-center gap-2 font-bold">
              <Avatar name={r} round size={28} />
              {r}
            </p>
          ))}
        </div>
        <details className="card p-4 text-sm" open>
          <summary className="cursor-pointer font-black">{t('mr.activity')}</summary>
          <ol className="mt-3 space-y-2 text-xs text-slate-600 dark:text-slate-300">
            {mr.events.map((e, i) => (
              <li key={i} className="break-words">
                {formatUnixMs(e.at)} {e.actor} {t(`mr.event.${e.kind}`)}{' '}
                {/^[0-9a-f]{40}$/.test(e.detail ?? '') ? e.detail?.slice(0, 10) : e.detail}
              </li>
            ))}
          </ol>
        </details>
      </aside>
    </div>
  );
}

function Changes() {
  const t = useTranslate();
  const { repo, mr } = useMr();
  const latest = mr.versions.length - 1;
  const [picked, setPicked] = useState<number | null>(null);
  const version = picked ?? latest;
  const query = useQuery({
    queryKey: ['mr-diff', repo, mr.iid, mr.head_sha, mr.versions.length, version],
    queryFn: () => projects.getMrDiff(repo, mr.iid, version === latest ? undefined : version),
  });
  return (
    <div className="space-y-4">
      {latest > 0 ? (
        <label className="flex items-center gap-2 text-sm">
          {t('mr.version')}
          <select
            className="input w-auto"
            value={version}
            onChange={(e) => {
              const next = Number(e.target.value);
              setPicked(next === latest ? null : next);
            }}
          >
            {mr.versions.map((v, i) => (
              <option key={i} value={i}>
                {i === latest ? t('mr.latest') : `#${i + 1}`} · {v.head.slice(0, 10)}
              </option>
            ))}
          </select>
        </label>
      ) : null}
      {query.isLoading ? <Loading label={t('app.states.loading')} /> : null}
      {query.isError ? <ErrorState error={query.error} onRetry={() => query.refetch()} /> : null}
      {query.data?.length === 0 ? <p className="text-sm">{t('mr.noChanges')}</p> : null}
      {query.data ? (
        <DiffView
          files={query.data}
          commits={mr.versions[version]}
          commentable={version === latest}
        />
      ) : null}
    </div>
  );
}

function Commits() {
  const t = useTranslate();
  const { repo, mr } = useMr();
  const query = useQuery({
    queryKey: ['mr-commits', repo, mr.iid, mr.head_sha, mr.target_sha],
    queryFn: () => projects.getMrCommits(repo, mr.iid),
  });
  if (query.isLoading) return <Loading label={t('app.states.loading')} />;
  if (query.isError) return <ErrorState error={query.error} onRetry={() => query.refetch()} />;
  return (
    <ol className="card rows overflow-hidden">
      {query.data?.map((c) => (
        <li key={c.sha} className="flex flex-wrap items-baseline gap-3 text-sm">
          <code className="text-xs text-slate-500 dark:text-slate-400">{c.sha.slice(0, 10)}</code>
          <span className="min-w-0 flex-1 truncate" title={c.message}>
            {c.message.split('\n')[0]}
          </span>
          <span className="text-xs text-slate-500 dark:text-slate-400">
            {c.author} · {formatUnixMs(c.at)}
          </span>
        </li>
      ))}
    </ol>
  );
}

export function MergeRequestDetail() {
  const { name = '', iid = '' } = useParams<{ name: string; iid: string }>();
  // Another merge request starts afresh: no open tab or half-filled form stays.
  return <Detail key={`${name}/${iid}`} name={name} iid={Number(iid)} />;
}

function Detail({ name, iid }: { name: string; iid: number }) {
  const t = useTranslate();
  const client = useQueryClient();
  const push = useToastsStore((s) => s.push);
  const [tab, setTab] = useState<Tab>('overview');
  const [editing, setEditing] = useState(false);
  const [busy, setBusy] = useState(false);
  const key = ['mr', name, iid];
  const query = useQuery({ queryKey: key, queryFn: () => projects.getMergeRequest(name, iid) });

  const act = async (change: () => Promise<MergeRequest>, done?: string) => {
    setBusy(true);
    try {
      client.setQueryData(key, await change());
      void client.invalidateQueries({ queryKey: ['mrs', name] });
      if (done) push('success', done);
      return true;
    } catch (error) {
      push('error', error instanceof Error ? error.message : t('app.states.error'));
      // It may have been refused because something moved.
      void query.refetch();
      return false;
    } finally {
      setBusy(false);
    }
  };

  if (query.isLoading) return <Loading label={t('app.states.loading')} />;
  const mr = query.data;
  if (!mr) return <ErrorState error={query.error} onRetry={() => query.refetch()} />;

  const conflicting = mr.checks.some((c) => c.name === 'no_conflicts' && !c.ok);
  const tabs: Tab[] = ['overview', 'changes', 'commits'];
  if (conflicting) tabs.push('conflicts');
  const shown = tabs.includes(tab) ? tab : 'overview';

  return (
    <MrContext.Provider value={{ repo: name, mr, busy, act }}>
      <section className="space-y-6">
        <div className="space-y-2">
          <div className="flex flex-wrap items-center gap-3">
            <h1 className="comic-name min-w-0 flex-1 basis-full break-words sm:basis-0 pl-1 text-2xl">
              {mr.title} <span>!{mr.iid}</span>
            </h1>
            <StateBadge state={mr.state} draft={mr.draft} />
            {mr.can.edit ? (
              <>
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() => setEditing(!editing)}
                >
                  {t('mr.edit')}
                </button>
                {mr.state !== 'merged' ? (
                  <button
                    type="button"
                    className="btn-secondary"
                    disabled={busy}
                    onClick={() =>
                      void act(() =>
                        projects.updateMergeRequest(name, iid, {
                          state: mr.state === 'opened' ? 'closed' : 'opened',
                        }),
                      )
                    }
                  >
                    {mr.state === 'opened' ? t('mr.close') : t('mr.reopen')}
                  </button>
                ) : null}
              </>
            ) : null}
          </div>
          <p className="flex flex-wrap items-center gap-2 text-sm">
            <Avatar name={mr.author} round size={28} />
            <strong>{mr.author}</strong> <code className="badge-info">{mr.source_branch}</code> →{' '}
            <code className="badge-neutral">{mr.target_branch}</code>
          </p>
        </div>
        {editing ? <EditForm onDone={() => setEditing(false)} /> : null}
        <div role="tablist" className="tabs">
          {tabs.map((item) => (
            <button
              key={item}
              type="button"
              role="tab"
              aria-selected={shown === item}
              className="tab"
              onClick={() => setTab(item)}
            >
              {t(`mr.tab.${item}`)}
            </button>
          ))}
        </div>
        <div role="tabpanel">
          {shown === 'overview' ? <Overview onConflicts={() => setTab('conflicts')} /> : null}
          {shown === 'changes' ? <Changes /> : null}
          {shown === 'commits' ? <Commits /> : null}
          {shown === 'conflicts' ? <ConflictPanel /> : null}
        </div>
      </section>
    </MrContext.Provider>
  );
}
