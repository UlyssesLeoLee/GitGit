import type { ReactNode } from 'react';

interface LoadingProps {
  label?: string;
  fullscreen?: boolean;
  /** Optional children rendered above the spinner (e.g. an action bar). */
  children?: ReactNode;
}

/**
 * Loading indicator with an `aria-live` polite region. Use the
 * `fullscreen` flag to take over the viewport (rarely needed —
 * prefer leaving page chrome visible).
 */
export function Loading({ label = 'Loading…', fullscreen = false, children }: LoadingProps) {
  const container = fullscreen
    ? 'fixed inset-0 z-40 flex items-center justify-center bg-white/80 dark:bg-slate-950/80'
    : 'flex items-center justify-center py-12';
  return (
    <div role="status" aria-live="polite" className={container}>
      <div className="flex flex-col items-center gap-3 font-bold text-slate-600 dark:text-slate-200">
        <span aria-hidden="true" className="burst h-14 w-14 animate-burst !p-0" />
        <span className="text-sm">{label}</span>
        {children}
      </div>
    </div>
  );
}
