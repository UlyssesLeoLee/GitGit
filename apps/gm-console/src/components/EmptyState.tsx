import type { ReactNode } from 'react';
import { Mascot, type Mood } from './Mascot';

interface EmptyStateProps {
  title?: string;
  description?: string;
  icon?: ReactNode;
  action?: ReactNode;
  /** How the mascot takes it, when there is no `icon`. */
  mood?: Mood;
}

/**
 * Empty-state placeholder. Used when a query returns an empty array
 * or a list has no items. Pass an `action` to provide the user a
 * next step (e.g. "Create key").
 */
export function EmptyState({
  title = 'Nothing here yet',
  description,
  icon,
  action,
  mood = 'idle',
}: EmptyStateProps) {
  return (
    <div
      role="status"
      className="card flex flex-col items-center gap-3 p-10 text-center text-slate-600 dark:text-slate-300"
    >
      <div aria-hidden="true" className="text-4xl">
        {icon ?? <Mascot mood={mood} size={170} />}
      </div>
      <p className="text-xl font-black text-slate-900 dark:text-white">{title}</p>
      {description ? <p className="max-w-md text-sm">{description}</p> : null}
      {action ? <div className="mt-2">{action}</div> : null}
    </div>
  );
}
