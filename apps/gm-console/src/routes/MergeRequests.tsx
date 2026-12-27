import { useState } from 'react';
import { Link, useParams } from 'react-router-dom';
import { useQuery } from '@tanstack/react-query';
import { projects } from '@/api';
import type { MrState } from '@/api/projects';
import { Avatar, EmptyState, ErrorState, Loading } from '@/components';
import { StateBadge } from '@/components/mr/StateBadge';
import { useTranslate } from '@/i18n/runtime';
import { formatUnixMs } from '@/lib/format';

const STATES: (MrState | 'all')[] = ['opened', 'merged', 'closed', 'all'];

export function MergeRequests() {
  const { name = '' } = useParams<{ name: string }>();
  const t = useTranslate();
  const [state, setState] = useState<MrState | 'all'>('opened');
  const query = useQuery({
    queryKey: ['mrs', name, state],
    queryFn: () => projects.listMergeRequests(name, state === 'all' ? undefined : state),
  });

  return (
    <section className="space-y-6">
      <header className="flex flex-wrap items-center gap-4">
        <h1 className="min-w-0 flex-1">{t('nav.mergeRequests')}</h1>
        <Link to={`/repos/${encodeURIComponent(name)}/merge_requests/new`} className="btn-primary">
          {t('mr.new')}
        </Link>
      </header>
      <div className="tabs">
        {STATES.map((s) => (
          <button
            key={s}
            type="button"
            aria-pressed={state === s}
            className="tab"
            onClick={() => setState(s)}
          >
            {t(`mr.state.${s}`)}
          </button>
        ))}
      </div>
      {query.isLoading ? <Loading label={t('app.states.loading')} /> : null}
      {query.isError ? <ErrorState error={query.error} onRetry={() => query.refetch()} /> : null}
      {query.data?.length === 0 ? <EmptyState title={t('mr.none')} /> : null}
      {query.data && query.data.length > 0 ? (
        <ul className="card rows overflow-hidden">
          {query.data.map((mr) => (
            <li key={mr.iid} className="flex flex-wrap items-center gap-3">
              <Avatar name={mr.author} round />
              <div className="min-w-[12rem] flex-1">
                <Link
                  to={`/repos/${encodeURIComponent(name)}/merge_requests/${mr.iid}`}
                  className="font-black hover:underline"
                >
                  {mr.title}
                </Link>
                <p className="truncate text-xs text-slate-500 dark:text-slate-400">
                  !{mr.iid} · {mr.author} · {mr.source_branch} → {mr.target_branch} ·{' '}
                  {formatUnixMs(mr.updated_at)}
                </p>
              </div>
              {mr.unresolved > 0 ? (
                <span className="badge-warning">{t('mr.unresolvedCount', [mr.unresolved])}</span>
              ) : null}
              {mr.approvals > 0 ? (
                <span className="badge-success">{t('mr.approvalCount', [mr.approvals])}</span>
              ) : null}
              <StateBadge state={mr.state} draft={mr.draft} />
            </li>
          ))}
        </ul>
      ) : null}
    </section>
  );
}
