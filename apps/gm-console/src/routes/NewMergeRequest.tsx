import { useState } from 'react';
import { useNavigate, useParams } from 'react-router-dom';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { projects } from '@/api';
import { ErrorState, Loading } from '@/components';
import { useTranslate } from '@/i18n/runtime';
import { splitNames } from '@/lib/names';

export function NewMergeRequest() {
  const { name = '' } = useParams<{ name: string }>();
  const t = useTranslate();
  const navigate = useNavigate();
  const client = useQueryClient();
  const branches = useQuery({
    queryKey: ['branches', name],
    queryFn: () => projects.listBranches(name),
  });
  const [source, setSource] = useState('');
  const [target, setTarget] = useState<string | null>(null);
  const [title, setTitle] = useState('');
  const [description, setDescription] = useState('');
  const [reviewers, setReviewers] = useState('');
  const [draft, setDraft] = useState(false);
  const into = target ?? branches.data?.find((b) => b.default)?.name ?? '';
  const create = useMutation({
    mutationFn: () =>
      projects.createMergeRequest(name, {
        title,
        description,
        source_branch: source,
        target_branch: into,
        draft,
        reviewers: splitNames(reviewers),
      }),
    onSuccess: (mr) => {
      void client.invalidateQueries({ queryKey: ['mrs', name] });
      navigate(`/repos/${encodeURIComponent(name)}/merge_requests/${mr.iid}`);
    },
  });

  if (branches.isLoading) return <Loading label={t('app.states.loading')} />;
  if (branches.isError)
    return <ErrorState error={branches.error} onRetry={() => branches.refetch()} />;

  const picker = (label: string, value: string, set: (v: string) => void, not: string) => (
    <label className="block flex-1 text-sm">
      {label}
      <select className="input mt-1" required value={value} onChange={(e) => set(e.target.value)}>
        <option value="">{t('mr.pickBranch')}</option>
        {branches.data
          ?.filter((b) => b.name !== not)
          .map((b) => (
            <option key={b.name}>{b.name}</option>
          ))}
      </select>
    </label>
  );

  return (
    <section className="space-y-6">
      <h1>{t('mr.new')}</h1>
      <form
        className="card space-y-4 p-5"
        onSubmit={(event) => {
          event.preventDefault();
          create.mutate();
        }}
      >
        <div className="flex flex-col gap-4 sm:flex-row">
          {picker(t('mr.source'), source, setSource, into)}
          {picker(t('mr.target'), into, setTarget, source)}
        </div>
        <label className="block text-sm">
          {t('mr.title')}
          <input
            className="input mt-1"
            required
            maxLength={255}
            value={title}
            onChange={(e) => setTitle(e.target.value)}
          />
        </label>
        <label className="block text-sm">
          {t('mr.description')}
          <textarea
            className="input mt-1"
            rows={6}
            value={description}
            onChange={(e) => setDescription(e.target.value)}
          />
        </label>
        <label className="block text-sm">
          {t('mr.reviewers')}
          <input
            className="input mt-1"
            placeholder={t('mr.namesHint')}
            value={reviewers}
            onChange={(e) => setReviewers(e.target.value)}
          />
        </label>
        <label className="flex items-center gap-2 text-sm">
          <input type="checkbox" checked={draft} onChange={(e) => setDraft(e.target.checked)} />
          {t('mr.asDraft')}
        </label>
        {create.isError ? <ErrorState error={create.error} /> : null}
        <button type="submit" className="btn-primary" disabled={create.isPending}>
          {t('mr.create')}
        </button>
      </form>
    </section>
  );
}
