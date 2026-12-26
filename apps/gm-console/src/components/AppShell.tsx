import { useEffect, useState, type ReactNode } from 'react';
import { Sidebar } from './Sidebar';

interface AppShellProps {
  children: ReactNode;
  /** Optional content rendered in the topbar (e.g. breadcrumbs). */
  topbar?: ReactNode;
}

/**
 * Application chrome: sidebar + topbar + main content. Mobile
 * collapses the sidebar into a drawer that the topbar toggle opens.
 */
export function AppShell({ children, topbar }: AppShellProps) {
  const [drawerOpen, setDrawerOpen] = useState(false);
  useEffect(() => {
    // Esc closes the mobile drawer.
    function onKey(e: KeyboardEvent): void {
      if (e.key === 'Escape') setDrawerOpen(false);
    }
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);
  return (
    <div className="flex min-h-screen">
      <Sidebar open={drawerOpen} onClose={() => setDrawerOpen(false)} />
      <div className="flex min-w-0 flex-1 flex-col">
        <header className="sticky top-0 z-20 flex h-16 shrink-0 items-center gap-3 border-b-[3px] border-[color:var(--ink)] bg-white pl-4 pr-44 dark:bg-slate-900 md:pl-8">
          <button
            type="button"
            className="btn-secondary md:hidden"
            onClick={() => setDrawerOpen((v) => !v)}
            aria-label={drawerOpen ? 'Close menu' : 'Open menu'}
            aria-expanded={drawerOpen}
          >
            ☰
          </button>
          <div className="min-w-0 flex-1 truncate text-sm">{topbar}</div>
        </header>
        <main className="mx-auto w-full min-w-0 max-w-7xl flex-1 px-4 py-8 md:px-8">
          {children}
        </main>
      </div>
    </div>
  );
}
