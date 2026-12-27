import { useThemeStore, type Theme } from '@/stores/theme';

const OPTIONS: ReadonlyArray<{ value: Theme; label: string }> = [
  { value: 'light', label: '☀' },
  { value: 'system', label: '◐' },
  { value: 'dark', label: '☾' },
];

/**
 * Three-way theme toggle. Compact, icon-only, accessible (radiogroup).
 * Persists to localStorage via the store.
 */
export function ThemeToggle() {
  const theme = useThemeStore((s) => s.theme);
  const setTheme = useThemeStore((s) => s.setTheme);
  return (
    <div
      role="radiogroup"
      aria-label="Theme"
      className="ink inline-flex overflow-hidden rounded-xl bg-white text-sm font-bold"
    >
      {OPTIONS.map((opt) => (
        <button
          key={opt.value}
          type="button"
          role="radio"
          aria-checked={theme === opt.value}
          aria-label={`Theme: ${opt.value}`}
          onClick={() => setTheme(opt.value)}
          className={
            'px-2.5 py-1.5 transition ' +
            (theme === opt.value ? 'bg-hero-yellow text-ink' : 'text-ink hover:bg-slate-100')
          }
        >
          <span aria-hidden="true">{opt.label}</span>
        </button>
      ))}
    </div>
  );
}
