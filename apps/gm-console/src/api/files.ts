import { getClient, resolveApiBaseUrl } from './client';

/** A file's content: its size, and where it is kept. */
export interface Blob {
  id: string;
  size: number;
  /** Set for content kept with Git LFS. */
  lfs: { oid: string; stored: boolean } | null;
}

export interface Entry {
  name: string;
  path: string;
  kind: 'dir' | 'file' | 'link' | 'submodule';
  blob: Blob | null;
  locked_by: string | null;
}

export interface Listing {
  /** `null` for a repository without commits. */
  commit: string | null;
  path: string;
  entries: Entry[];
}

export interface FileLock {
  id: string;
  path: string;
  owner: string;
  locked_at: number;
}

export interface FileView {
  commit: string;
  path: string;
  blob: Blob;
  text: string | null;
  lock: FileLock | null;
}

export interface Version {
  commit: string;
  author: string;
  at: number;
  subject: string;
  path: string;
  /** `null` where the commit deleted the file. */
  blob: Blob | null;
}

export interface LargeFiles {
  enabled: boolean;
  max_file_size_mb: number;
  objects: number;
  bytes: number;
  locks: FileLock[];
}

const at = (repo: string) => `/repos/${encodeURIComponent(repo)}`;

async function get<T>(url: string, params?: Record<string, unknown>): Promise<T> {
  return (await getClient().get<T>(url, { params })).data;
}

export const listTree = (repo: string, ref: string, path: string) =>
  get<Listing>(`${at(repo)}/tree`, { ref, path });

export const getFile = (repo: string, ref: string, path: string) =>
  get<FileView>(`${at(repo)}/file`, { ref, path });

export const listVersions = (repo: string, ref: string, path: string, limit: number) =>
  get<{ versions: Version[]; more: boolean }>(`${at(repo)}/versions`, { ref, path, limit });

export const getLargeFiles = (repo: string) => get<LargeFiles>(`${at(repo)}/lfs`);

export async function lockFile(repo: string, path: string): Promise<FileLock> {
  return (await getClient().post<FileLock>(`${at(repo)}/locks`, { path })).data;
}

export async function unlockFile(repo: string, id: string, force: boolean): Promise<void> {
  await getClient().delete(`${at(repo)}/locks/${encodeURIComponent(id)}`, { params: { force } });
}

/**
 * Where the files of one commit can be read without the credential, for
 * `<img>`, `<video>` and the 3D loaders. A model finds its textures below
 * the same address.
 */
export async function mediaBase(repo: string, commit: string): Promise<string> {
  const { base } = await get<{ base: string }>(`${at(repo)}/media`, { ref: commit });
  return resolveApiBaseUrl() + base;
}

export function mediaUrl(base: string, path: string): string {
  return base + path.split('/').map(encodeURIComponent).join('/');
}
