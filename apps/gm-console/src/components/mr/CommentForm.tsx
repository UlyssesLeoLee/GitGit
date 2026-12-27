import { useId, useState, type ReactNode } from 'react';
import { useTranslate } from '@/i18n/runtime';

interface CommentFormProps {
  submitLabel: string;
  initial?: string;
  /** Resolves to whether it was accepted; the text is kept if not. */
  onSubmit: (body: string) => Promise<boolean>;
  onCancel?: () => void;
  /** Text to put in with one click, such as a suggestion block. */
  insert?: { label: string; text: string };
  children?: ReactNode;
}

export function CommentForm(props: CommentFormProps) {
  const { submitLabel, initial = '', onSubmit, onCancel, insert, children } = props;
  const t = useTranslate();
  const id = useId();
  const [body, setBody] = useState(initial);
  const [sending, setSending] = useState(false);

  return (
    <form
      className="space-y-2 py-2"
      onSubmit={(event) => {
        event.preventDefault();
        setSending(true);
        void onSubmit(body)
          .then((ok) => ok && setBody(''))
          .finally(() => setSending(false));
      }}
    >
      <label htmlFor={id} className="sr-only">
        {t('mr.comment')}
      </label>
      <textarea
        id={id}
        className="input font-mono"
        rows={4}
        value={body}
        placeholder={t('mr.commentPlaceholder')}
        onChange={(e) => setBody(e.target.value)}
      />
      {children}
      <div className="flex flex-wrap gap-2">
        <button
          type="submit"
          className="btn-primary px-3 py-1"
          disabled={sending || body.trim().length === 0}
        >
          {submitLabel}
        </button>
        {insert ? (
          <button
            type="button"
            className="btn-secondary px-3 py-1"
            onClick={() => setBody((b) => (b ? `${b}\n${insert.text}` : insert.text))}
          >
            {insert.label}
          </button>
        ) : null}
        {onCancel ? (
          <button type="button" className="btn-secondary px-3 py-1" onClick={onCancel}>
            {t('app.actions.cancel')}
          </button>
        ) : null}
      </div>
    </form>
  );
}
