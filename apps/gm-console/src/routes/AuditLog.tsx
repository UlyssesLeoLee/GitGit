import { useQuery } from '@tanstack/react-query';
import { identity } from '@/api';
import { Avatar, EmptyState, ErrorState, Loading } from '@/components';
import { formatUnixMs } from '@/lib/format';
import { useTranslate } from '@/i18n/runtime';

/** Who changed which account, team or permission, and when. */
export function AuditLog() {
  const t = useTranslate();
  const query = useQuery({ queryKey: ['audit'], queryFn: identity.auditLog });
  if (query.isLoading) return <Loading label={t('app.states.loading')} />;
  if (query.isError) return <ErrorState error={query.error} onRetry={() => query.refetch()} />;
  const items = query.data ?? [];
  return (
    <section className="space-y-6">
      <header>
        <h1>{t('nav.audit')}</h1>
        <p className="mt-2 text-sm text-slate-700 dark:text-slate-300">{t('admin.auditHint')}</p>
      </header>
      {items.length === 0 ? (
        <EmptyState title={t('admin.noAudit')} />
      ) : (
        <ol className="card rows overflow-hidden">
          {items.map((e, i) => (
            <li key={i} className="flex flex-wrap items-center gap-3 text-sm">
              <Avatar name={e.actor} round size={32} />
              <strong>{e.actor}</strong>
              <span className="badge-info font-mono">{e.action}</span>
              <span className="min-w-0 flex-1 break-words font-mono text-xs">
                {e.target} {e.detail}
              </span>
              <span className="text-xs text-slate-600 dark:text-slate-300">
                {formatUnixMs(e.at_unix_ms)}
              </span>
            </li>
          ))}
        </ol>
      )}
    </section>
  );
}
