/**
 * Application entrypoint. Mounts the Svelte 5 root component under
 * `#app` after wiring the global CSS. The order is important:
 * `app.css` must be loaded before any component renders so the
 * data-theme attribute resolves to the right palette on first paint.
 */
import { mount } from 'svelte';
import App from './App.svelte';
import './app.css';

/**
 * `[FACT]` The mock layer (`src/mocks/handlers.ts`) exists so the shell
 * can run without a Rust binary behind it - but nothing installed it
 * outside the tests, so `pnpm dev` in a plain browser always showed a
 * shell with nothing in it. That made the UI impossible to look at
 * outside the packaged desktop app.
 *
 * `[FACT]` It is installed HERE, in development only, and only when the
 * Tauri bridge is absent: inside the desktop app the real backend
 * answers, and the import is dynamic so the mock's fixtures never
 * reach a production bundle.
 */
async function installDevMock(): Promise<void> {
  if (!import.meta.env.DEV) return;
  if (typeof window === 'undefined') return;
  const bridge = (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  if (bridge) return;
  const { installMock } = await import('./mocks/handlers');
  installMock();
}

let app: ReturnType<typeof mount> | undefined;

async function start(): Promise<void> {
  await installDevMock();
  const target = document.getElementById('app');
  if (!target) {
    throw new Error('mount target #app not found — index.html is missing the element');
  }
  app = mount(App, {
    target,
    props: {},
  });
}

void start();

export default app;
