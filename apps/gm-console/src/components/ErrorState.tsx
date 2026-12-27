import type { ReactNode } from 'react';
import { ApiError, NetworkError } from '@/api/errors';
import { Mascot } from './Mascot';

interface ErrorStateProps {
  error: unknown;
  title?: string;
  onRetry?: () => void;
  /** Override the descriptive text under the title. */
  description?: ReactNode;
}

function describe(error: unknown): { title: string; body: ReactNode } {
  if (error instanceof NetworkError) {
    return {
      title: 'Network error',
      body: 'Could not reach the backend. Check that gitgit-server is running and reachable.',
    };
  }
  if (error instanceof ApiError) {
    return {
      title: error.isUnauthenticated ? 'Authentication required' : 'Request failed',
      body: (
        <span className="block">
          <span className="block">{error.message}</span>
          {error.code ? (
            <span className="mt-1 block font-mono text-xs text-slate-600 dark:text-slate-300">
              code: {error.code}
            </span>
          ) : null}
        </span>
      ),
    };
  }
  if (error instanceof Error) {
    return { title: 'Unexpected error', body: error.message };
  }
  return { title: 'Unexpected error', body: 'Unknown failure' };
}

/**
 * Error placeholder with an optional retry button. Treats ApiError
 * and NetworkError specially so the user sees actionable messages.
 */
export function ErrorState({ error, title, onRetry, description }: ErrorStateProps) {
  const info = describe(error);
  return (
    <div role="alert" className="card flex items-center gap-5 p-5">
      <Mascot mood="oops" size={96} />
      <div className="flex min-w-0 flex-col items-start gap-3">
        <p className="text-lg font-black text-rose-700 dark:text-rose-300">{title ?? info.title}</p>
        <div className="text-sm">{description ?? info.body}</div>
        {onRetry ? (
          <button
            type="button"
            onClick={onRetry}
            className="btn-secondary"
            aria-label="Retry request"
          >
            Retry
          </button>
        ) : null}
      </div>
    </div>
  );
}
