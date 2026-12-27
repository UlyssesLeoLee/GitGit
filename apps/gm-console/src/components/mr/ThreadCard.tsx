import { useState } from 'react';
import { projects } from '@/api';
import type { Note, Thread } from '@/api/projects';
import { Avatar } from '@/components/Avatar';
import { formatUnixMs } from '@/lib/format';
import { splitSuggestions } from '@/lib/suggestions';
import { useTranslate } from '@/i18n/runtime';
import { useCredentialsStore } from '@/stores/credentials';
import { CommentForm } from './CommentForm';
import { useMr } from './context';

function NoteView({ thread, note }: { thread: Thread; note: Note }) {
  const t = useTranslate();
  const { repo, mr, busy, act } = useMr();
  const me = useCredentialsStore((s) => s.credential?.user);
  const [editing, setEditing] = useState(false);
  const usable =
    mr.state === 'opened' &&
    mr.can.push_to_source &&
    thread.position?.side === 'new' &&
    !thread.position.outdated;

  return (
    <li className="flex gap-5 py-2">
      <Avatar name={note.author} round />
      <div className="bubble min-w-0 flex-1 space-y-2">
        <p className="flex flex-wrap items-baseline gap-2 text-xs text-slate-500 dark:text-slate-400">
          <strong className="text-slate-800 dark:text-slate-100">{note.author}</strong>
          <span>{formatUnixMs(note.created_at)}</span>
          {note.edited_at ? <span>{t('mr.edited')}</span> : null}
          {note.author === me && !editing ? (
            <button type="button" className="hover:underline" onClick={() => setEditing(true)}>
              {t('mr.edit')}
            </button>
          ) : null}
          {note.author === me ? (
            <button
              type="button"
              className="font-bold text-rose-700 hover:underline dark:text-rose-300"
              disabled={busy}
              onClick={() => {
                if (window.confirm(t('mr.confirmDeleteNote'))) {
                  void act(() => projects.deleteNote(repo, mr.iid, thread.id, note.id));
                }
              }}
            >
              {t('app.actions.delete')}
            </button>
          ) : null}
        </p>
        {editing ? (
          <CommentForm
            initial={note.body}
            submitLabel={t('app.actions.save')}
            onCancel={() => setEditing(false)}
            onSubmit={async (body) => {
              const ok = await act(() => projects.editNote(repo, mr.iid, thread.id, note.id, body));
              if (ok) setEditing(false);
              return ok;
            }}
          />
        ) : (
          splitSuggestions(note.body).map((part, i) =>
            part.kind === 'text' ? (
              <p key={i} className="whitespace-pre-wrap break-words text-sm">
                {part.text}
              </p>
            ) : (
              <div key={i} className="ink overflow-hidden rounded-lg">
                <div className="flex items-center justify-between gap-2 border-b-2 border-slate-200 px-2 py-1 text-xs dark:border-slate-700">
                  <span>{t('mr.suggestion')}</span>
                  {note.applied.includes(part.index) ? (
                    <span className="badge-success">{t('mr.applied')}</span>
                  ) : usable ? (
                    <button
                      type="button"
                      className="btn-secondary px-2 py-1 text-xs"
                      disabled={busy}
                      onClick={() =>
                        void act(
                          () =>
                            projects.applySuggestion(repo, mr.iid, thread.id, note.id, part.index),
                          t('mr.suggestionApplied'),
                        )
                      }
                    >
                      {t('mr.apply')}
                    </button>
                  ) : null}
                </div>
                <pre className="overflow-x-auto bg-emerald-50 p-2 text-xs dark:bg-emerald-950/40">
                  {part.text || t('mr.removesLines')}
                </pre>
              </div>
            ),
          )
        )}
      </div>
    </li>
  );
}

/** One discussion: its comments, a reply box and the resolve switch. */
export function ThreadCard({ thread, showPosition }: { thread: Thread; showPosition?: boolean }) {
  const t = useTranslate();
  const { repo, mr, busy, act } = useMr();
  const [open, setOpen] = useState(!thread.resolved_by);
  const [replying, setReplying] = useState(false);
  const p = thread.position;

  return (
    <article className="py-1" aria-label={t('mr.thread')}>
      {p && showPosition ? (
        <p className="flex items-center gap-2 pt-2 font-mono text-xs text-slate-500 dark:text-slate-400">
          <span className="truncate">
            {p.path}:{p.line}
          </span>
          {p.outdated ? <span className="badge-warning font-sans">{t('mr.outdated')}</span> : null}
        </p>
      ) : null}
      {thread.resolved_by ? (
        <button
          type="button"
          className="py-2 text-xs text-slate-500 hover:underline dark:text-slate-400"
          aria-expanded={open}
          onClick={() => setOpen(!open)}
        >
          {t('mr.resolvedBy', [thread.resolved_by])} · {open ? t('mr.hide') : t('mr.show')}
        </button>
      ) : null}
      {open ? (
        <>
          <ul className="space-y-1">
            {thread.notes.map((note) => (
              <NoteView key={note.id} thread={thread} note={note} />
            ))}
          </ul>
          <div className="flex flex-wrap gap-4 pb-2 pl-[60px]">
            {replying ? (
              <div className="w-full">
                <CommentForm
                  submitLabel={t('mr.reply')}
                  onCancel={() => setReplying(false)}
                  onSubmit={async (body) => {
                    const ok = await act(() =>
                      projects.replyToThread(repo, mr.iid, thread.id, body),
                    );
                    if (ok) setReplying(false);
                    return ok;
                  }}
                />
              </div>
            ) : (
              <button
                type="button"
                className="text-xs font-bold text-brand-700 hover:underline dark:text-brand-200"
                onClick={() => setReplying(true)}
              >
                {t('mr.reply')}
              </button>
            )}
            {thread.resolvable && mr.can.edit ? (
              <button
                type="button"
                className="text-xs font-bold text-brand-700 hover:underline dark:text-brand-200"
                disabled={busy}
                onClick={() => {
                  const resolve = !thread.resolved_by;
                  void act(() => projects.resolveThread(repo, mr.iid, thread.id, resolve)).then(
                    (ok) => ok && setOpen(!resolve),
                  );
                }}
              >
                {thread.resolved_by ? t('mr.unresolve') : t('mr.resolve')}
              </button>
            ) : null}
          </div>
        </>
      ) : null}
    </article>
  );
}
