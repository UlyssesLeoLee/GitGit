import { Link, useLocation } from 'react-router-dom';
import clsx from 'clsx';
import { useTranslate } from '@/i18n/runtime';
import { Avatar } from './Avatar';
import { Icon, type IconName } from './Icon';
import { LocaleSwitcher } from './LocaleSwitcher';
import { ThemeToggle } from './ThemeToggle';

interface NavItem {
  to: string;
  label: string;
  icon: IconName;
  active: boolean;
}

interface SidebarProps {
  open: boolean;
  onClose: () => void;
}

/** The repository in a path, decoded; `null` outside of one. */
function repoIn(pathname: string): string | null {
  const segment = /^\/repos\/([^/]+)/.exec(pathname)?.[1];
  if (!segment) return null;
  try {
    return decodeURIComponent(segment);
  } catch {
    return segment;
  }
}

/**
 * Navigation. Inside a repository its own pages come first, then the pages
 * of the whole server, then administration. On mobile it slides in as a
 * drawer (`open` prop); on `md:` it becomes a persistent column.
 */
export function Sidebar({ open, onClose }: SidebarProps) {
  const t = useTranslate();
  const { pathname } = useLocation();
  const repo = repoIn(pathname);
  const under = (prefix: string) => pathname === prefix || pathname.startsWith(`${prefix}/`);

  const list = (label: string, items: NavItem[]) => (
    <nav aria-label={label} className="space-y-1">
      {items.map((item) => (
        <Link
          key={item.to}
          to={item.to}
          onClick={onClose}
          aria-current={item.active ? 'page' : undefined}
          className="nav-link"
        >
          <Icon name={item.icon} />
          {item.label}
        </Link>
      ))}
    </nav>
  );
  const heading = 'px-3 pb-1 pt-5 font-comic text-sm font-black tracking-wider text-hero-yellow';

  let project: NavItem[] = [];
  if (repo) {
    const base = `/repos/${encodeURIComponent(repo)}`;
    const page = (suffix: string, key: string, icon: IconName): NavItem => ({
      to: base + suffix,
      label: t(key),
      icon,
      active: suffix ? under(base + suffix) : pathname === base,
    });
    project = [
      page('', 'nav.overview', 'overview'),
      page('/files', 'nav.files', 'folder'),
      page('/merge_requests', 'nav.mergeRequests', 'merge'),
      page('/large_files', 'nav.largeFiles', 'video'),
      page('/members', 'nav.members', 'members'),
      page('/settings', 'nav.rules', 'rules'),
    ];
  }

  return (
    <>
      {/* Mobile backdrop */}
      <div
        aria-hidden="true"
        onClick={onClose}
        className={
          'fixed inset-0 z-30 bg-ink/60 transition-opacity md:hidden ' +
          (open ? 'opacity-100' : 'pointer-events-none opacity-0')
        }
      />
      <aside
        aria-label="Primary"
        className={clsx(
          'sidebar fixed inset-y-0 left-0 z-40 flex w-64 shrink-0 flex-col overflow-y-auto p-4 transition-transform md:sticky md:top-0 md:h-screen md:translate-x-0',
          open ? 'translate-x-0' : '-translate-x-full md:translate-x-0',
        )}
      >
        <header className="flex flex-col gap-1">
          <span className="comic-title text-2xl">{t('app.title')}</span>
          <span className="text-xs text-white">{t('app.subtitle')}</span>
        </header>
        <div className="flex-1 pb-4">
          {repo ? (
            <>
              <p className="flex items-center gap-2 px-1 pb-2 pt-5 font-black text-white">
                <Avatar name={repo} size={30} />
                <span className="truncate" title={repo}>
                  {repo}
                </span>
              </p>
              {list(repo, project)}
            </>
          ) : null}
          <p className={heading}>{t('nav.work')}</p>
          {list('Sections', [
            {
              to: '/',
              label: t('app.nav.repos'),
              icon: 'repos',
              active: pathname === '/' || (under('/repos') && !repo),
            },
            { to: '/vault', label: t('app.nav.vault'), icon: 'vault', active: under('/vault') },
            {
              to: '/settings',
              label: t('app.nav.settings'),
              icon: 'settings',
              active: under('/settings'),
            },
          ])}
          <p className={heading}>{t('nav.admin')}</p>
          {list(t('nav.admin'), [
            {
              to: '/admin/users',
              label: t('nav.users'),
              icon: 'user',
              active: under('/admin/users'),
            },
            {
              to: '/admin/teams',
              label: t('nav.teams'),
              icon: 'members',
              active: under('/admin/teams'),
            },
            {
              to: '/admin/audit',
              label: t('nav.audit'),
              icon: 'audit',
              active: under('/admin/audit'),
            },
          ])}
        </div>
        <footer className="flex items-center justify-between gap-2 border-t-[3px] border-ink pt-4">
          <LocaleSwitcher />
          <ThemeToggle />
        </footer>
      </aside>
    </>
  );
}
