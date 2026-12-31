import { useQuery } from '@tanstack/react-query';
import { files } from '@/api';
import type { Blob } from '@/api/files';

/** One file as it was in one commit. */
export interface FileAt {
  commit: string;
  path: string;
  blob: Blob;
}

/** The address of a file, once the server has given one out. */
export function useMediaUrl(repo: string, commit: string | undefined, path: string) {
  const query = useQuery({
    queryKey: ['media', repo, commit],
    queryFn: () => files.mediaBase(repo, commit ?? ''),
    enabled: Boolean(commit),
    // The server keeps an unused address for an hour.
    staleTime: 30 * 60 * 1000,
    refetchOnWindowFocus: false,
  });
  return { url: query.data ? files.mediaUrl(query.data, path) : null, error: query.error };
}

/** Whether there is content to show at all. */
export function isStored(blob: Blob): boolean {
  return !blob.lfs || blob.lfs.stored;
}
