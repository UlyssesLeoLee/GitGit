import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import type { Blob, FileView, Version } from '@/api/files';
import { FileDetail } from '@/routes/FileDetail';
import { Files } from '@/routes/Files';
import { LargeFiles } from '@/routes/LargeFiles';
import { DiffView } from '@/components/mr/DiffView';
import { MrContext } from '@/components/mr/context';
import type { FileDiff, MergeRequest } from '@/api/projects';
import { extensionOf, formatTime, mediaKind } from '@/lib/media';
import { MESSAGES } from '@/i18n/runtime';
import { useCredentialsStore } from '@/stores/credentials';
import { useLocaleStore } from '@/stores/locale';

const api = vi.hoisted(() => {
  const module = () =>
    new Proxy({} as Record<string, ReturnType<typeof vi.fn>>, {
      get: (all, name: string) => (all[name] ??= vi.fn()),
      has: () => true,
    });
  return { files: module(), projects: module() };
});
vi.mock('@/api', () => api);
// jsdom has no WebGL. What matters here is which models it is asked for.
vi.mock('@/components/media/ModelView', () => ({
  default: ({ models }: { models: { url: string }[] }) => (
    <div>models: {models.map((m) => m.url).join(' ')}</div>
  ),
}));

const { files, projects } = api;
const large = (size: number, stored = true): Blob => ({
  id: String(size).padStart(40, '0'),
  size,
  lfs: { oid: String(size).padStart(64, '0'), stored },
});
const version = (n: number, path: string, blob: Blob | null = large(n * 1024)): Version => ({
  commit: String(n).repeat(40),
  author: 'dev',
  at: n * 1000,
  subject: `cut ${n}`,
  path,
  blob,
});
const view = (path: string, over: Partial<FileView> = {}): FileView => ({
  commit: '9'.repeat(40),
  path,
  blob: large(3 * 1024),
  text: null,
  lock: null,
  ...over,
});

function open(at: string) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[at]}>
        <Routes>
          <Route path="/repos/:name/files" element={<Files />} />
          <Route path="/repos/:name/files/view" element={<FileDetail />} />
          <Route path="/repos/:name/large_files" element={<LargeFiles />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  for (const module of [files, projects]) Object.values(module).forEach((f) => f.mockReset());
  useLocaleStore.setState({ locale: 'en' });
  useCredentialsStore.setState({ credential: { user: 'dev', password: 'x' } });
  files.mediaBase.mockImplementation((_: string, commit: string) =>
    Promise.resolve(`/m/${commit[0]}/`),
  );
  files.mediaUrl.mockImplementation((base: string, path: string) => base + path);
  projects.listBranches.mockResolvedValue([{ name: 'main', default: true }]);
});

describe('what a file is', () => {
  it('goes by the end of its name', () => {
    expect(['a.MP4', 'x/b.glb', 'c.png', 'd.wav', 'e.pdf', 'f.blend'].map(mediaKind)).toEqual([
      'video',
      'model',
      'image',
      'audio',
      'pdf',
      'other',
    ]);
    expect(['a.b/c', '.mp4', 'x.tar.GZ'].map(extensionOf)).toEqual(['', '', 'gz']);
  });

  it('shows a position with its hours only when there are some', () => {
    expect([0, 61.5, 3723.25, NaN].map(formatTime)).toEqual([
      '0:00.00',
      '1:01.50',
      '1:02:03.25',
      '—',
    ]);
  });

  it('has the same messages in both languages', () => {
    const shape = (o: object): unknown =>
      Object.entries(o).map(([k, v]) => [k, typeof v === 'object' ? shape(v) : typeof v]);
    expect(shape(MESSAGES.en.files)).toEqual(shape(MESSAGES['zh-CN'].files));
  });
});

describe('Files', () => {
  it('lists a folder with locks and large files', async () => {
    files.listTree.mockResolvedValue({
      commit: '1',
      path: 'art',
      entries: [
        { name: 'sub', path: 'art/sub', kind: 'dir', blob: null, locked_by: null },
        { name: 'a.mp4', path: 'art/a.mp4', kind: 'file', blob: large(2048), locked_by: 'max' },
        { name: 'b.glb', path: 'art/b.glb', kind: 'file', blob: large(1, false), locked_by: null },
      ],
    });
    open('/repos/demo/files?ref=main&path=art');
    const row = (await screen.findByRole('link', { name: 'a.mp4' })).closest('tr')!;
    expect(files.listTree).toHaveBeenCalledWith('demo', 'main', 'art');
    expect(within(row).getByText('Locked by max')).toBeInTheDocument();
    expect(within(row).getByText('2.0 KB')).toBeInTheDocument();
    expect(screen.getByText('Content missing')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'a.mp4' })).toHaveAttribute(
      'href',
      '/repos/demo/files/view?ref=main&path=art%2Fa.mp4',
    );
    await userEvent.click(screen.getByRole('link', { name: 'sub' }));
    await waitFor(() => expect(files.listTree).toHaveBeenLastCalledWith('demo', 'main', 'art/sub'));
  });

  it('says so when there is nothing yet', async () => {
    files.listTree.mockResolvedValue({ commit: null, path: '', entries: [] });
    open('/repos/demo/files');
    expect(await screen.findByText(MESSAGES.en.files.emptyRepo)).toBeInTheDocument();
  });
});

describe('FileDetail', () => {
  const film = '/repos/demo/files/view?ref=main&path=a.mp4';

  it('plays a film and compares two versions on one set of controls', async () => {
    files.getFile.mockResolvedValue(view('a.mp4'));
    files.listVersions.mockResolvedValue({
      versions: [version(3, 'a.mp4'), version(2, 'a.mp4'), version(1, 'old.mp4')],
      more: false,
    });
    open(film);
    expect(await screen.findByLabelText('a.mp4')).toHaveAttribute('src', '/m/9/a.mp4');
    expect(screen.getByRole('link', { name: 'Download' })).toHaveAttribute(
      'href',
      '/m/9/a.mp4?download=1',
    );

    // The one before the newest, unless another is picked.
    await userEvent.click(await screen.findByRole('button', { name: 'Compare' }));
    const before = () => document.querySelector('video[aria-label="Before"]') as HTMLVideoElement;
    await waitFor(() => expect(before()).toHaveAttribute('src', '/m/2/a.mp4'));
    await userEvent.click(screen.getByRole('radio', { name: 'Before 11111111' }));
    await waitFor(() => expect(before()).toHaveAttribute('src', '/m/1/old.mp4'));
    const after = document.querySelector('video[aria-label="After"]') as HTMLVideoElement;
    expect(after).toHaveAttribute('src', '/m/3/a.mp4');
    expect(screen.getByText('1.0 KB → 3.0 KB (+2.0 KB)')).toBeInTheDocument();

    for (const [v, duration] of [
      [before(), 5],
      [after, 10],
    ] as const) {
      Object.defineProperty(v, 'duration', { value: duration });
      v.play = vi.fn().mockResolvedValue(undefined);
      v.pause = vi.fn();
      fireEvent.loadedMetadata(v);
    }
    fireEvent.change(screen.getByRole('slider', { name: 'Position' }), { target: { value: '8' } });
    expect([before().currentTime, after.currentTime]).toEqual([5, 8]);
    await userEvent.click(screen.getByRole('button', { name: 'Play' }));
    expect(before().play).toHaveBeenCalled();
    expect(after.play).toHaveBeenCalled();
    await userEvent.click(screen.getByRole('button', { name: 'Next frame' }));
    expect(after.pause).toHaveBeenCalled();
    expect(after.currentTime).toBeCloseTo(8 + 1 / 30);
  });

  it('shows a model, then two versions of it side by side', async () => {
    files.getFile.mockResolvedValue(view('s.glb'));
    files.listVersions.mockResolvedValue({
      versions: [version(2, 's.glb'), version(1, 's.glb')],
      more: false,
    });
    open('/repos/demo/files/view?ref=&path=s.glb');
    expect(await screen.findByText('models: /m/9/s.glb')).toBeInTheDocument();
    await userEvent.click(await screen.findByRole('button', { name: 'Compare' }));
    expect(await screen.findByText('models: /m/1/s.glb /m/2/s.glb')).toBeInTheDocument();
  });

  it('compares pictures in four ways', async () => {
    files.getFile.mockResolvedValue(view('p.png', { blob: { ...large(5), lfs: null } }));
    files.listVersions.mockResolvedValue({
      versions: [version(2, 'p.png'), version(1, 'p.png')],
      more: false,
    });
    open('/repos/demo/files/view?ref=&path=p.png');
    await userEvent.click(await screen.findByRole('button', { name: 'Compare' }));
    await userEvent.click(await screen.findByRole('button', { name: 'Swipe' }));
    fireEvent.change(screen.getByRole('slider', { name: 'Swipe' }), { target: { value: '25' } });
    expect(screen.getByAltText('After').style.clipPath).toBe('inset(0 0 0 25%)');
    await userEvent.click(screen.getByRole('button', { name: 'Onion skin' }));
    expect(screen.getByAltText('After').style.opacity).toBe('0.25');
    await userEvent.click(screen.getByRole('button', { name: 'Difference' }));
    expect(screen.getByText(MESSAGES.en.files.differenceHint)).toBeInTheDocument();
  });

  it('says what is wrong when the content is not here or was deleted', async () => {
    files.getFile.mockResolvedValue(view('a.mp4', { blob: large(9, false) }));
    files.listVersions.mockResolvedValue({
      versions: [version(2, 'a.mp4'), version(1, 'a.mp4', null)],
      more: false,
    });
    open(film);
    expect(await screen.findByText(MESSAGES.en.files.notStored)).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Download' })).toBeNull();
    await userEvent.click(await screen.findByRole('button', { name: 'Compare' }));
    expect(screen.getByText(MESSAGES.en.files.deletedVersion)).toBeInTheDocument();
  });

  it('shows text as text', async () => {
    files.getFile.mockResolvedValue(
      view('n.txt', { text: 'hello', blob: { ...large(5), lfs: null } }),
    );
    files.listVersions.mockResolvedValue({ versions: [version(1, 'n.txt')], more: false });
    open('/repos/demo/files/view?ref=&path=n.txt');
    expect(await screen.findByText('hello')).toBeInTheDocument();
  });

  it("locks a file, and asks before removing somebody else's lock", async () => {
    files.listVersions.mockResolvedValue({ versions: [version(1, 'a.mp4')], more: false });
    files.getFile.mockResolvedValueOnce(view('a.mp4'));
    files.getFile.mockResolvedValue(
      view('a.mp4', { lock: { id: 'L1', path: 'a.mp4', owner: 'max', locked_at: 1 } }),
    );
    files.lockFile.mockResolvedValue({});
    files.unlockFile.mockResolvedValue(undefined);
    open(film);
    await userEvent.click(await screen.findByRole('button', { name: 'Lock' }));
    expect(files.lockFile).toHaveBeenCalledWith('demo', 'a.mp4');
    const force = await screen.findByRole('button', { name: 'Force unlock' });
    const ask = vi.spyOn(window, 'confirm').mockReturnValue(false);
    await userEvent.click(force);
    expect(files.unlockFile).not.toHaveBeenCalled();
    ask.mockReturnValue(true);
    await userEvent.click(force);
    expect(files.unlockFile).toHaveBeenCalledWith('demo', 'L1', true);
    ask.mockRestore();
  });
});

describe('LargeFiles', () => {
  it('shows what is used, and lets the owner of a lock remove it', async () => {
    files.getLargeFiles.mockResolvedValue({
      enabled: true,
      max_file_size_mb: 0,
      objects: 12,
      bytes: 5 * 1024 ** 3,
      locks: [{ id: 'L2', path: 'a b.glb', owner: 'dev', locked_at: 1 }],
    });
    files.unlockFile.mockResolvedValue(undefined);
    open('/repos/demo/large_files');
    expect(await screen.findByText('5.0 GB')).toBeInTheDocument();
    expect(screen.getByText('No limit')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Unlock' }));
    expect(files.unlockFile).toHaveBeenCalledWith('demo', 'L2', false);
  });
});

describe('a merge request', () => {
  it('compares the content of a large file instead of its pointer', async () => {
    const line = { kind: '+', old: null, new: 1, text: 'oid sha256:0' };
    const file: FileDiff = {
      old_path: 's.glb',
      new_path: 's.glb',
      status: 'modified',
      additions: 1,
      deletions: 1,
      binary: false,
      truncated: false,
      hunks: [{ header: '@@', lines: [line] }],
      old_blob: large(1024),
      new_blob: large(2048),
    };
    render(
      <QueryClientProvider client={new QueryClient()}>
        <MrContext.Provider
          value={{
            repo: 'demo',
            mr: { threads: [] } as unknown as MergeRequest,
            busy: false,
            act: vi.fn(),
          }}
        >
          <DiffView files={[file]} commits={{ base: '1', head: '2' }} commentable />
        </MrContext.Provider>
      </QueryClientProvider>,
    );
    expect(screen.queryByText('oid sha256:0')).toBeNull();
    await userEvent.click(screen.getByRole('button', { name: 'Compare' }));
    expect(await screen.findByText('models: /m/1/s.glb /m/2/s.glb')).toBeInTheDocument();
  });
});
