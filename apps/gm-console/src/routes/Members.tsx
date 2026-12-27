import { useState } from 'react';
import { useParams } from 'react-router-dom';
import { useQuery } from '@tanstack/react-query';
import { identity } from '@/api';
import { ROLES, type MemberRole, type SubjectKind } from '@/api/identity';
import { Avatar, EmptyState, ErrorState, Loading } from '@/components';
import { useAction } from '@/lib/useAction';
import { useTranslate } from '@/i18n/runtime';

function RoleSelect(props: {
  label: string;
  value: MemberRole;
  disabled?: boolean;
  onChange: (role: MemberRole) => void;
}) {
  const t = useTranslate();
  return (
    <select
      className="input w-auto"
      aria-label={props.label}
      value={props.value}
      disabled={props.disabled}
      onChange={(e) => props.onChange(e.target.value as MemberRole)}
    >
      {ROLES.map((role) => (
        <option key={role} value={role}>
          {t(`admin.roles.${role}`)}
        </option>
      ))}
    </select>
  );
}

/** Who may do what in one repository. */
export function Members() {
  const { name: repo = '' } = useParams<{ name: string }>();
  const t = useTranslate();
  const { busy, act } = useAction('members');
  const [kind, setKind] = useState<SubjectKind>('user');
  const [name, setName] = useState('');
  const [role, setRole] = useState<MemberRole>('developer');
  const query = useQuery({
    queryKey: ['members', repo],
    queryFn: () => identity.listMembers(repo),
  });

  if (query.isLoading) return <Loading label={t('app.states.loading')} />;
  if (query.isError) return <ErrorState error={query.error} onRetry={() => query.refetch()} />;
  const items = query.data ?? [];

  return (
    <section className="space-y-6">
      <header>
        <h1>{t('nav.members')}</h1>
        <p className="mt-2 text-sm text-slate-700 dark:text-slate-300">{t('admin.membersHint')}</p>
      </header>
      <form
        className="card flex flex-wrap items-end gap-3 p-4"
        onSubmit={(event) => {
          event.preventDefault();
          void act(() => identity.putMember(repo, kind, name.trim(), role)).then(
            (ok) => ok && setName(''),
          );
        }}
      >
        <select
          className="input w-auto"
          aria-label={t('admin.kind')}
          value={kind}
          onChange={(e) => setKind(e.target.value as SubjectKind)}
        >
          <option value="user">{t('admin.user')}</option>
          <option value="team">{t('admin.team')}</option>
        </select>
        <input
          className="input min-w-[12rem] flex-1"
          aria-label={t('admin.name')}
          placeholder={t('admin.name')}
          required
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
        <RoleSelect label={t('admin.role')} value={role} onChange={setRole} />
        <button type="submit" className="btn-primary" disabled={busy}>
          {t('admin.addMember')}
        </button>
      </form>
      {items.length === 0 ? (
        <EmptyState title={t('admin.noMembers')} />
      ) : (
        <ul className="card rows overflow-hidden">
          {items.map((m) => (
            <li key={`${m.kind}:${m.name}`} className="flex flex-wrap items-center gap-3">
              <Avatar name={m.name} round={m.kind === 'user'} />
              <span className="min-w-[8rem] flex-1 truncate font-bold">{m.name}</span>
              <span className="badge-neutral">{t(`admin.${m.kind}`)}</span>
              <RoleSelect
                label={t('admin.roleOf', [m.name])}
                value={m.role}
                disabled={busy}
                onChange={(next) => void act(() => identity.putMember(repo, m.kind, m.name, next))}
              />
              <button
                type="button"
                className="btn-danger px-3 py-1"
                aria-label={t('admin.removeNamed', [m.name])}
                disabled={busy}
                onClick={() => {
                  if (window.confirm(t('admin.removeNamed', [m.name]))) {
                    void act(() => identity.removeMember(repo, m.kind, m.name));
                  }
                }}
              >
                {t('admin.remove')}
              </button>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
