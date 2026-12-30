import { useState, type ReactNode } from 'react';
import { useParams } from 'react-router-dom';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { projects } from '@/api';
import type {
  Allowed,
  ApprovalRule,
  MergeSettings,
  RepoSettings as Settings,
  Role,
  SettingsSection,
} from '@/api/projects';
import { ErrorState, Loading } from '@/components';
import { useTranslate } from '@/i18n/runtime';
import { splitNames } from '@/lib/names';
import { useToastsStore } from '@/stores/toasts';

const ROLES: (Role | '')[] = ['developer', 'maintainer', 'owner', ''];

/** A comma-separated field that keeps what is being typed. */
function Names(props: { label: string; value: string[]; onChange: (v: string[]) => void }) {
  const [text, setText] = useState(props.value.join(', '));
  return (
    <label className="block text-xs">
      {props.label}
      <input
        className="input mt-1"
        value={text}
        onChange={(e) => {
          setText(e.target.value);
          props.onChange(splitNames(e.target.value));
        }}
      />
    </label>
  );
}

function Text(props: { label: string; value: string; onChange: (v: string) => void }) {
  return (
    <label className="block text-xs">
      {props.label}
      <input
        className="input mt-1 font-mono"
        value={props.value}
        onChange={(e) => props.onChange(e.target.value)}
      />
    </label>
  );
}

function Check(props: { label: string; value: boolean; onChange: (v: boolean) => void }) {
  return (
    <label className="flex items-center gap-2 text-sm">
      <input
        type="checkbox"
        checked={props.value}
        onChange={(e) => props.onChange(e.target.checked)}
      />
      {props.label}
    </label>
  );
}

function Select<T extends string>(props: {
  label: string;
  value: T;
  options: { value: T; label: string }[];
  onChange: (v: T) => void;
}) {
  return (
    <label className="block text-xs">
      {props.label}
      <select
        className="input mt-1"
        value={props.value}
        onChange={(e) => props.onChange(e.target.value as T)}
      >
        {props.options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
    </label>
  );
}

function AllowedFields(props: { legend: string; value: Allowed; onChange: (v: Allowed) => void }) {
  const t = useTranslate();
  const { value, onChange } = props;
  return (
    <fieldset className="grid gap-3 sm:grid-cols-3">
      <legend className="mb-1 text-sm font-medium">{props.legend}</legend>
      <Select<Role | ''>
        label={t('rules.role')}
        value={value.role ?? ''}
        options={ROLES.map((r) => ({ value: r, label: t(`rules.roles.${r || 'none'}`) }))}
        onChange={(role) => onChange({ ...value, role: role || null })}
      />
      <Names
        label={t('rules.users')}
        value={value.users}
        onChange={(users) => onChange({ ...value, users })}
      />
      <Names
        label={t('rules.teams')}
        value={value.teams}
        onChange={(teams) => onChange({ ...value, teams })}
      />
    </fieldset>
  );
}

/** Rows with an id of their own, so removing one does not shift the rest. */
function List<T>(props: {
  items: T[];
  empty: string;
  blank: () => T;
  onChange: (items: T[]) => void;
  children: (item: T, set: (item: T) => void) => ReactNode;
}) {
  const t = useTranslate();
  const { items, onChange } = props;
  const [ids, setIds] = useState(() => items.map((_, i) => i));
  return (
    <div className="space-y-3">
      {items.length === 0 ? (
        <p className="text-sm text-slate-500 dark:text-slate-400">{props.empty}</p>
      ) : null}
      {items.map((item, i) => (
        <div
          key={ids[i]}
          className="space-y-3 rounded-xl border-2 border-dashed border-slate-300 p-3 dark:border-slate-600"
        >
          {props.children(item, (next) => onChange(items.map((o, j) => (j === i ? next : o))))}
          <button
            type="button"
            className="text-xs font-bold text-rose-700 hover:underline dark:text-rose-300"
            onClick={() => {
              setIds(ids.filter((_, j) => j !== i));
              onChange(items.filter((_, j) => j !== i));
            }}
          >
            {t('rules.remove')}
          </button>
        </div>
      ))}
      <button
        type="button"
        className="btn-secondary"
        onClick={() => {
          setIds([...ids, Math.max(-1, ...ids) + 1]);
          onChange([...items, props.blank()]);
        }}
      >
        {t('rules.add')}
      </button>
    </div>
  );
}

function Section<K extends SettingsSection>(props: {
  repo: string;
  section: K;
  settings: Settings;
  children: (value: Settings[K], set: (value: Settings[K]) => void) => ReactNode;
}) {
  const { repo, section, settings } = props;
  const t = useTranslate();
  const client = useQueryClient();
  const push = useToastsStore((s) => s.push);
  const [value, setValue] = useState<Settings[K]>(settings[section]);
  const save = useMutation({
    mutationFn: () => projects.putSettings(repo, section, settings.revision, value),
    onSuccess: (next) => {
      client.setQueryData(['repo-settings', repo], next);
      push('success', t('settings.saveSuccess'));
    },
  });
  return (
    <form
      className="card space-y-4 p-4"
      aria-label={t(`rules.section.${section}`)}
      onSubmit={(event) => {
        event.preventDefault();
        save.mutate();
      }}
    >
      <div>
        <h2 className="caption mb-3">{t(`rules.section.${section}`)}</h2>
        <p className="text-sm text-slate-500 dark:text-slate-400">{t(`rules.hint.${section}`)}</p>
      </div>
      {props.children(value, setValue)}
      {save.isError ? <ErrorState error={save.error} /> : null}
      <button type="submit" className="btn-primary" disabled={save.isPending}>
        {t('app.actions.save')}
      </button>
    </form>
  );
}

const nobody = (): Allowed => ({ role: null, users: [], teams: [] });
const maintainers = (): Allowed => ({ ...nobody(), role: 'maintainer' });

export function RepoSettings() {
  const { name = '' } = useParams<{ name: string }>();
  const t = useTranslate();
  const query = useQuery({
    queryKey: ['repo-settings', name],
    queryFn: () => projects.getSettings(name),
    // A refetch must not change the revision under a half-filled form.
    refetchOnWindowFocus: false,
  });
  if (query.isLoading) return <Loading label={t('app.states.loading')} />;
  const settings = query.data;
  if (!settings) return <ErrorState error={query.error} onRetry={() => query.refetch()} />;
  const common = { repo: name, settings };

  return (
    <section className="space-y-6">
      <h1>{t('nav.rules')}</h1>
      <Section {...common} section="protected_branches">
        {(rules, set) => (
          <List
            items={rules}
            empty={t('rules.nothingProtected')}
            onChange={set}
            blank={() => ({
              pattern: '',
              push: maintainers(),
              merge: maintainers(),
              allow_force_push: false,
              code_owner_approval: false,
            })}
          >
            {(rule, put) => (
              <>
                <Text
                  label={t('rules.branchPattern')}
                  value={rule.pattern}
                  onChange={(pattern) => put({ ...rule, pattern })}
                />
                <AllowedFields
                  legend={t('rules.push')}
                  value={rule.push}
                  onChange={(v) => put({ ...rule, push: v })}
                />
                <AllowedFields
                  legend={t('rules.merge')}
                  value={rule.merge}
                  onChange={(v) => put({ ...rule, merge: v })}
                />
                <Check
                  label={t('rules.forcePush')}
                  value={rule.allow_force_push}
                  onChange={(v) => put({ ...rule, allow_force_push: v })}
                />
                <Check
                  label={t('rules.codeOwners')}
                  value={rule.code_owner_approval}
                  onChange={(v) => put({ ...rule, code_owner_approval: v })}
                />
              </>
            )}
          </List>
        )}
      </Section>

      <Section {...common} section="protected_tags">
        {(rules, set) => (
          <List
            items={rules}
            empty={t('rules.nothingProtected')}
            onChange={set}
            blank={() => ({ pattern: '', create: maintainers() })}
          >
            {(rule, put) => (
              <>
                <Text
                  label={t('rules.tagPattern')}
                  value={rule.pattern}
                  onChange={(pattern) => put({ ...rule, pattern })}
                />
                <AllowedFields
                  legend={t('rules.create')}
                  value={rule.create}
                  onChange={(v) => put({ ...rule, create: v })}
                />
              </>
            )}
          </List>
        )}
      </Section>

      <Section {...common} section="push_rules">
        {(rules, set) => (
          <div className="space-y-3">
            {(
              [
                'commit_message',
                'commit_message_forbidden',
                'branch_name',
                'author_email',
                'file_name_forbidden',
              ] as const
            ).map((key) => (
              <Text
                key={key}
                label={t(`rules.pushRule.${key}`)}
                value={rules[key]}
                onChange={(v) => set({ ...rules, [key]: v })}
              />
            ))}
            <label className="block text-xs">
              {t('rules.pushRule.max_file_size_mb')}
              <input
                type="number"
                min={0}
                className="input mt-1"
                value={rules.max_file_size_mb}
                onChange={(e) => set({ ...rules, max_file_size_mb: Number(e.target.value) })}
              />
            </label>
            {(['prevent_secrets', 'deny_delete_tag', 'require_dco'] as const).map((key) => (
              <Check
                key={key}
                label={t(`rules.pushRule.${key}`)}
                value={rules[key]}
                onChange={(v) => set({ ...rules, [key]: v })}
              />
            ))}
          </div>
        )}
      </Section>

      <Section {...common} section="lfs">
        {(lfs, set) => (
          <div className="space-y-3">
            <Check
              label={t('rules.lfsEnabled')}
              value={lfs.enabled}
              onChange={(enabled) => set({ ...lfs, enabled })}
            />
            <label className="block text-xs">
              {t('rules.lfsMax')}
              <input
                type="number"
                min={0}
                className="input mt-1"
                value={lfs.max_file_size_mb}
                onChange={(e) => set({ ...lfs, max_file_size_mb: Number(e.target.value) })}
              />
            </label>
          </div>
        )}
      </Section>

      <Section {...common} section="merge_requests">
        {(m, set) => (
          <div className="space-y-4">
            <div className="grid gap-3 sm:grid-cols-2">
              <Select
                label={t('rules.method')}
                value={m.method}
                options={(['merge', 'semi_linear', 'fast_forward'] as const).map((v) => ({
                  value: v,
                  label: t(`rules.methods.${v}`),
                }))}
                onChange={(method: MergeSettings['method']) => set({ ...m, method })}
              />
              <Select
                label={t('rules.squash')}
                value={m.squash}
                options={(['never', 'allow', 'encourage', 'require'] as const).map((v) => ({
                  value: v,
                  label: t(`rules.squashes.${v}`),
                }))}
                onChange={(squash: MergeSettings['squash']) => set({ ...m, squash })}
              />
            </div>
            {(
              [
                'remove_source_branch',
                'require_resolved_threads',
                'prevent_author_approval',
                'prevent_committer_approval',
                'reset_approvals_on_push',
              ] as const
            ).map((key) => (
              <Check
                key={key}
                label={t(`rules.mergeRule.${key}`)}
                value={m[key]}
                onChange={(v) => set({ ...m, [key]: v })}
              />
            ))}
            <h3 className="text-sm font-semibold">{t('rules.approvalRules')}</h3>
            <List<ApprovalRule>
              items={m.approval_rules}
              empty={t('rules.noApprovalRules')}
              onChange={(approval_rules) => set({ ...m, approval_rules })}
              blank={() => ({ name: '', required: 1, users: [], teams: [], branch: '' })}
            >
              {(rule, put) => (
                <div className="grid gap-3 sm:grid-cols-2">
                  <Text
                    label={t('rules.ruleName')}
                    value={rule.name}
                    onChange={(v) => put({ ...rule, name: v })}
                  />
                  <label className="block text-xs">
                    {t('rules.required')}
                    <input
                      type="number"
                      min={0}
                      className="input mt-1"
                      value={rule.required}
                      onChange={(e) => put({ ...rule, required: Number(e.target.value) })}
                    />
                  </label>
                  <Names
                    label={t('rules.approverUsers')}
                    value={rule.users}
                    onChange={(users) => put({ ...rule, users })}
                  />
                  <Names
                    label={t('rules.teams')}
                    value={rule.teams}
                    onChange={(teams) => put({ ...rule, teams })}
                  />
                  <Text
                    label={t('rules.targetPattern')}
                    value={rule.branch}
                    onChange={(branch) => put({ ...rule, branch })}
                  />
                </div>
              )}
            </List>
          </div>
        )}
      </Section>
    </section>
  );
}
