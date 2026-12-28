import { Fragment, useState } from 'react';
import clsx from 'clsx';
import { projects } from '@/api';
import type { DiffLine, FileDiff, Side } from '@/api/projects';
import { useTranslate } from '@/i18n/runtime';
import { Compare } from '@/components/media/Compare';
import { Preview } from '@/components/media/Preview';
import { formatBytes } from '@/lib/format';
import { CommentForm } from './CommentForm';
import { ThreadCard } from './ThreadCard';
import { useMr } from './context';

const LINE_CLASS: Record<string, string> = {
  '+': 'bg-[#d3f9e2] dark:bg-[#14523a]',
  '-': 'bg-[#ffdfda] dark:bg-[#6b2338]',
};

/** A removed line belongs to the old file, every other line to the new. */
function anchor(line: DiffLine): { side: Side; line: number } | null {
  if (line.kind === '-' && line.old) return { side: 'old', line: line.old };
  if (line.new) return { side: 'new', line: line.new };
  return null;
}

interface Commits {
  base: string;
  head: string;
}

/** A file whose lines say nothing: shown as what it is, once asked for. */
function MediaChange({ file, commits }: { file: FileDiff; commits: Commits }) {
  const t = useTranslate();
  const { repo } = useMr();
  const [open, setOpen] = useState(false);
  const { old_blob: old, new_blob: now } = file;
  const before = old && { commit: commits.base, path: file.old_path, blob: old };
  const after = now && { commit: commits.head, path: file.new_path, blob: now };
  const one = after ?? before;
  return (
    <div className="space-y-3 p-3 text-sm">
      <div className="flex flex-wrap items-center gap-3">
        <span>{t(old?.lfs || now?.lfs ? 'files.large' : 'mr.binary')}</span>
        <span className="font-mono text-xs">
          {[before, after].map((f) => (f ? formatBytes(f.blob.size) : '—')).join(' → ')}
        </span>
        {one ? (
          <button type="button" className="btn-secondary" onClick={() => setOpen(!open)}>
            {t(open ? 'mr.hide' : before && after ? 'files.compare' : 'files.preview')}
          </button>
        ) : null}
      </div>
      {open && before && after ? <Compare repo={repo} before={before} after={after} /> : null}
      {open && one && !(before && after) ? <Preview repo={repo} file={one} /> : null}
    </div>
  );
}

function FileCard({
  file,
  commits,
  commentable,
}: {
  file: FileDiff;
  commits: Commits | undefined;
  commentable: boolean;
}) {
  const t = useTranslate();
  const { repo, mr, act } = useMr();
  const [open, setOpen] = useState(true);
  const [writing, setWriting] = useState<string | null>(null);
  // The lines of a pointer are about where the content is, not about it.
  const media = Boolean(commits && (file.binary || file.old_blob?.lfs || file.new_blob?.lfs));

  const threadsAt = (line: DiffLine) =>
    commentable
      ? mr.threads.filter((th) => {
          const p = th.position;
          if (!p || p.outdated) return false;
          return p.side === 'new'
            ? p.path === file.new_path && p.line === line.new
            : p.path === file.old_path && p.line === line.old;
        })
      : [];

  return (
    <section className="card overflow-hidden" aria-label={file.new_path}>
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
        className="flex w-full items-center gap-3 border-b-[3px] border-[color:var(--ink)] bg-slate-100 px-3 py-2 text-left text-sm font-bold dark:bg-slate-900"
      >
        <span className="min-w-0 flex-1 truncate font-mono">
          {file.old_path === file.new_path ? file.new_path : `${file.old_path} → ${file.new_path}`}
        </span>
        <span className="badge-neutral">{t(`mr.fileStatus.${file.status}`)}</span>
        {media ? null : (
          <>
            <span className="text-xs text-emerald-700 dark:text-emerald-400">
              +{file.additions}
            </span>
            <span className="text-xs text-rose-700 dark:text-rose-400">−{file.deletions}</span>
          </>
        )}
      </button>
      {open && commits && media ? <MediaChange file={file} commits={commits} /> : null}
      {open && !media && (file.binary || file.truncated) ? (
        <p className="p-3 text-sm text-slate-500 dark:text-slate-400">
          {file.binary ? t('mr.binary') : t('mr.tooLarge')}
        </p>
      ) : null}
      {open && !media && file.hunks.length > 0 ? (
        <div className="overflow-x-auto">
          <table className="w-full border-collapse font-mono text-xs">
            <tbody>
              {file.hunks.map((hunk, h) => (
                <Fragment key={h}>
                  <tr className="bg-brand-50 text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                    <td colSpan={4} className="px-3 py-1">
                      {hunk.header}
                    </td>
                  </tr>
                  {hunk.lines.map((line, i) => {
                    const at = anchor(line);
                    const key = `${h}:${i}`;
                    const threads = threadsAt(line);
                    return (
                      <Fragment key={key}>
                        <tr className={clsx('group', LINE_CLASS[line.kind])}>
                          <td className="w-6 text-center">
                            {commentable && at ? (
                              <button
                                type="button"
                                className="rounded px-1 text-brand-600 opacity-0 hover:bg-brand-600 hover:text-white focus:opacity-100 group-hover:opacity-100"
                                aria-label={t('mr.commentOnLine', [at.line])}
                                onClick={() => setWriting(writing === key ? null : key)}
                              >
                                +
                              </button>
                            ) : null}
                          </td>
                          <td className="w-10 select-none px-1 text-right text-slate-500 dark:text-slate-300">
                            {line.old}
                          </td>
                          <td className="w-10 select-none px-1 text-right text-slate-500 dark:text-slate-300">
                            {line.new}
                          </td>
                          <td className="whitespace-pre px-2">
                            <span className="select-none">
                              {line.kind === '\\' ? '' : line.kind}
                            </span>
                            {line.text}
                          </td>
                        </tr>
                        {threads.length > 0 || writing === key ? (
                          <tr>
                            <td colSpan={4} className="space-y-2 p-3 font-sans">
                              {threads.map((th) => (
                                <ThreadCard key={th.id} thread={th} />
                              ))}
                              {writing === key && at ? (
                                <CommentForm
                                  submitLabel={t('mr.addComment')}
                                  onCancel={() => setWriting(null)}
                                  insert={
                                    at.side === 'new'
                                      ? {
                                          label: t('mr.insertSuggestion'),
                                          text: `\`\`\`suggestion:-0+0\n${line.text.replace(/\r$/, '')}\n\`\`\``,
                                        }
                                      : undefined
                                  }
                                  onSubmit={async (body) => {
                                    const path = at.side === 'new' ? file.new_path : file.old_path;
                                    const ok = await act(() =>
                                      projects.addThread(repo, mr.iid, {
                                        body,
                                        position: { ...at, path, head_sha: mr.head_sha },
                                      }),
                                    );
                                    if (ok) setWriting(null);
                                    return ok;
                                  }}
                                />
                              ) : null}
                            </td>
                          </tr>
                        ) : null}
                      </Fragment>
                    );
                  })}
                </Fragment>
              ))}
            </tbody>
          </table>
        </div>
      ) : null}
    </section>
  );
}

/** `commentable` is false for an earlier version: its lines are history. */
export function DiffView({
  files,
  commits,
  commentable,
}: {
  files: FileDiff[];
  commits?: Commits;
  commentable: boolean;
}) {
  return (
    <div className="space-y-4">
      {files.map((file) => (
        <FileCard
          key={`${file.old_path}\0${file.new_path}`}
          file={file}
          commits={commits}
          commentable={commentable}
        />
      ))}
    </div>
  );
}
