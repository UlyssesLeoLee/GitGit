import { useToastsStore } from '@/stores/toasts';
import clsx from 'clsx';

const KIND_CLASSES: Record<string, string> = {
  success: 'bg-[#6ce8a2] text-ink',
  error: 'bg-[#ff9a8c] text-ink',
  info: 'bg-white text-ink',
  warning: 'bg-hero-yellow text-ink',
};

/**
 * Toast viewport. Mount this once at the app root. Reads the active
 * toast list from the store and renders each as a dismissable card.
 */
export function Toasts() {
  const toasts = useToastsStore((s) => s.toasts);
  const dismiss = useToastsStore((s) => s.dismiss);
  return (
    <div
      aria-live="polite"
      aria-atomic="false"
      className="pointer-events-none fixed bottom-4 right-4 z-50 flex w-full max-w-sm flex-col gap-2"
    >
      {toasts.map((t) => (
        <div
          key={t.id}
          className={clsx(
            'pointer-events-auto ink animate-slide-up rounded-2xl p-3 font-bold shadow-[4px_4px_0_var(--ink)]',
            KIND_CLASSES[t.kind] ?? KIND_CLASSES.info,
          )}
          role={t.kind === 'error' ? 'alert' : 'status'}
        >
          <div className="flex items-start gap-3">
            <p className="flex-1 text-sm">{t.message}</p>
            <button
              type="button"
              onClick={() => dismiss(t.id)}
              aria-label="Dismiss notification"
              className="text-lg font-black leading-none"
            >
              ×
            </button>
          </div>
        </div>
      ))}
    </div>
  );
}
