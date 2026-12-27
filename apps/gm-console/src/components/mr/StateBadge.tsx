import type { MrState } from '@/api/projects';
import { useTranslate } from '@/i18n/runtime';

export function StateBadge({ state, draft }: { state: MrState; draft: boolean }) {
  const t = useTranslate();
  if (state === 'opened' && draft) return <span className="badge-neutral">{t('mr.draft')}</span>;
  const tone = { opened: 'badge-success', merged: 'badge-info', closed: 'badge-danger' }[state];
  return <span className={tone}>{t(`mr.state.${state}`)}</span>;
}
