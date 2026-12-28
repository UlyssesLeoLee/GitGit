import { lazy, Suspense } from 'react';
import { BrowserRouter, Navigate, Route, Routes } from 'react-router-dom';
import {
  AppShell,
  Breadcrumbs,
  ErrorBoundary,
  Loading,
  LoginGate,
  RepoCrumbs,
  Toasts,
} from '@/components';
import { useTranslate } from '@/i18n/runtime';

const Home = lazy(() => import('./routes/Home').then((m) => ({ default: m.Home })));
const RepoDetail = lazy(() =>
  import('./routes/RepoDetail').then((m) => ({ default: m.RepoDetail })),
);
const Files = lazy(() => import('./routes/Files').then((m) => ({ default: m.Files })));
const FileDetail = lazy(() =>
  import('./routes/FileDetail').then((m) => ({ default: m.FileDetail })),
);
const LargeFiles = lazy(() =>
  import('./routes/LargeFiles').then((m) => ({ default: m.LargeFiles })),
);
const MergeRequests = lazy(() =>
  import('./routes/MergeRequests').then((m) => ({ default: m.MergeRequests })),
);
const NewMergeRequest = lazy(() =>
  import('./routes/NewMergeRequest').then((m) => ({ default: m.NewMergeRequest })),
);
const MergeRequestDetail = lazy(() =>
  import('./routes/MergeRequestDetail').then((m) => ({ default: m.MergeRequestDetail })),
);
const RepoSettings = lazy(() =>
  import('./routes/RepoSettings').then((m) => ({ default: m.RepoSettings })),
);
const Members = lazy(() => import('./routes/Members').then((m) => ({ default: m.Members })));
const Users = lazy(() => import('./routes/Users').then((m) => ({ default: m.Users })));
const Teams = lazy(() => import('./routes/Teams').then((m) => ({ default: m.Teams })));
const AuditLog = lazy(() => import('./routes/AuditLog').then((m) => ({ default: m.AuditLog })));
const Vault = lazy(() => import('./routes/Vault').then((m) => ({ default: m.Vault })));
const VaultKeyDetail = lazy(() =>
  import('./routes/VaultKeyDetail').then((m) => ({ default: m.VaultKeyDetail })),
);
const VaultDiff = lazy(() => import('./routes/VaultDiff').then((m) => ({ default: m.VaultDiff })));
const VaultRestore = lazy(() =>
  import('./routes/VaultRestore').then((m) => ({ default: m.VaultRestore })),
);
const Settings = lazy(() => import('./routes/Settings').then((m) => ({ default: m.Settings })));
const NotFound = lazy(() => import('./routes/NotFound').then((m) => ({ default: m.NotFound })));

const LAZY_FALLBACK = (
  <div className="py-12">
    <Loading label="Loading…" />
  </div>
);

/** The trail of a page of the server; both are message keys. */
function Topbar({ title, area, to }: { title: string; area?: string; to?: string }) {
  const t = useTranslate();
  const page = { label: t(title) };
  return <Breadcrumbs trail={area ? [{ label: t(area), to }, page] : [page]} />;
}

/**
 * Application root. Hosts the router, app shell, and top-level
 * error boundary. Route components are code-split for fast first
 * paint; each route also wraps its content in its own ErrorBoundary
 * for granular failure isolation.
 *
 * `[FACT]` `LoginGate` sits *outside* `AppShell`, not inside it. Every
 * route below it talks to `/api/*`, which requires the admin credential,
 * so gating only the content area would render a working sidebar over a
 * body full of failed queries. The gate wraps the whole tree so the
 * first thing an unauthenticated operator sees is the sign-in form.
 */
export function App() {
  return (
    <BrowserRouter>
      <ErrorBoundary scope="App">
        <LoginGate>
          <AppShell
            topbar={
              <Routes>
                <Route path="/" element={<Topbar title="nav.repositories" />} />
                <Route path="/repos/:name" element={<RepoCrumbs />} />
                <Route path="/repos/:name/files" element={<RepoCrumbs page="nav.files" />} />
                <Route path="/repos/:name/files/view" element={<RepoCrumbs page="nav.files" />} />
                <Route
                  path="/repos/:name/large_files"
                  element={<RepoCrumbs page="nav.largeFiles" />}
                />
                <Route
                  path="/repos/:name/merge_requests"
                  element={<RepoCrumbs page="nav.mergeRequests" />}
                />
                <Route
                  path="/repos/:name/merge_requests/new"
                  element={<RepoCrumbs page="mr.new" />}
                />
                <Route
                  path="/repos/:name/merge_requests/:iid"
                  element={<RepoCrumbs page="nav.mergeRequests" />}
                />
                <Route path="/repos/:name/settings" element={<RepoCrumbs page="nav.rules" />} />
                <Route path="/repos/:name/members" element={<RepoCrumbs page="nav.members" />} />
                <Route
                  path="/admin/users"
                  element={<Topbar area="nav.admin" title="nav.users" />}
                />
                <Route
                  path="/admin/teams"
                  element={<Topbar area="nav.admin" title="nav.teams" />}
                />
                <Route
                  path="/admin/audit"
                  element={<Topbar area="nav.admin" title="nav.audit" />}
                />
                <Route path="/vault" element={<Topbar title="app.nav.vault" />} />
                <Route
                  path="/vault/:key"
                  element={<Topbar title="vault.keyName" area="app.nav.vault" to="/vault" />}
                />
                <Route
                  path="/vault/:key/diff"
                  element={<Topbar title="vault.diff.title" area="app.nav.vault" to="/vault" />}
                />
                <Route
                  path="/vault/:key/restore"
                  element={<Topbar title="vault.restore.title" area="app.nav.vault" to="/vault" />}
                />
                <Route path="/settings" element={<Topbar title="app.nav.settings" />} />
                {/*
                  `[FACT]` The content `<Routes>` below carries `/404` and
                  `*`; this one did not, so every unmatched path left the
                  topbar with no route to match and React Router logged
                  `No routes matched location` on each render — including
                  the one the 404 page itself triggers. A `<Routes>` with
                  no match renders nothing, so the visible symptom was an
                  empty topbar above the 404 page rather than a crash.
                */}
                <Route path="/404" element={<Topbar title="nav.notFound" />} />
                <Route path="*" element={<Topbar title="nav.notFound" />} />
              </Routes>
            }
          >
            <Suspense fallback={LAZY_FALLBACK}>
              <Routes>
                <Route
                  path="/"
                  element={
                    <ErrorBoundary scope="route:home">
                      <Home />
                    </ErrorBoundary>
                  }
                />
                <Route
                  path="/repos/:name"
                  element={
                    <ErrorBoundary scope="route:repo-detail">
                      <RepoDetail />
                    </ErrorBoundary>
                  }
                />
                <Route
                  path="/repos/:name/files"
                  element={
                    <ErrorBoundary scope="route:files">
                      <Files />
                    </ErrorBoundary>
                  }
                />
                <Route
                  path="/repos/:name/files/view"
                  element={
                    <ErrorBoundary scope="route:file">
                      <FileDetail />
                    </ErrorBoundary>
                  }
                />
                <Route
                  path="/repos/:name/large_files"
                  element={
                    <ErrorBoundary scope="route:large-files">
                      <LargeFiles />
                    </ErrorBoundary>
                  }
                />
                <Route
                  path="/repos/:name/merge_requests"
                  element={
                    <ErrorBoundary scope="route:mrs">
                      <MergeRequests />
                    </ErrorBoundary>
                  }
                />
                <Route
                  path="/repos/:name/merge_requests/new"
                  element={
                    <ErrorBoundary scope="route:mr-new">
                      <NewMergeRequest />
                    </ErrorBoundary>
                  }
                />
                <Route
                  path="/repos/:name/merge_requests/:iid"
                  element={
                    <ErrorBoundary scope="route:mr-detail">
                      <MergeRequestDetail />
                    </ErrorBoundary>
                  }
                />
                <Route
                  path="/repos/:name/settings"
                  element={
                    <ErrorBoundary scope="route:repo-settings">
                      <RepoSettings />
                    </ErrorBoundary>
                  }
                />
                <Route
                  path="/repos/:name/members"
                  element={
                    <ErrorBoundary scope="route:members">
                      <Members />
                    </ErrorBoundary>
                  }
                />
                <Route
                  path="/admin/users"
                  element={
                    <ErrorBoundary scope="route:users">
                      <Users />
                    </ErrorBoundary>
                  }
                />
                <Route
                  path="/admin/teams"
                  element={
                    <ErrorBoundary scope="route:teams">
                      <Teams />
                    </ErrorBoundary>
                  }
                />
                <Route
                  path="/admin/audit"
                  element={
                    <ErrorBoundary scope="route:audit">
                      <AuditLog />
                    </ErrorBoundary>
                  }
                />
                <Route
                  path="/vault"
                  element={
                    <ErrorBoundary scope="route:vault">
                      <Vault />
                    </ErrorBoundary>
                  }
                />
                <Route
                  path="/vault/:key/diff"
                  element={
                    <ErrorBoundary scope="route:vault-diff">
                      <VaultDiff />
                    </ErrorBoundary>
                  }
                />
                <Route
                  path="/vault/:key/restore"
                  element={
                    <ErrorBoundary scope="route:vault-restore">
                      <VaultRestore />
                    </ErrorBoundary>
                  }
                />
                <Route
                  path="/vault/:key"
                  element={
                    <ErrorBoundary scope="route:vault-key">
                      <VaultKeyDetail />
                    </ErrorBoundary>
                  }
                />
                <Route
                  path="/settings"
                  element={
                    <ErrorBoundary scope="route:settings">
                      <Settings />
                    </ErrorBoundary>
                  }
                />
                <Route path="/404" element={<NotFound />} />
                <Route path="*" element={<Navigate to="/404" replace />} />
              </Routes>
            </Suspense>
          </AppShell>
          <Toasts />
        </LoginGate>
      </ErrorBoundary>
    </BrowserRouter>
  );
}
