import { files } from '@/api';
import type { FileLock } from '@/api/files';
import { useTranslate } from '@/i18n/runtime';
import { useAction } from '@/lib/useAction';
import { useCredentialsStore } from '@/stores/credentials';

/** Lock a file, or remove its lock; somebody else's only after asking. */
export function LockButton({
  repo,
  path,
  lock,
  reload,
}: {
  repo: string;
  path: string;
  lock: FileLock | null;
  /** The query that shows the lock. */
  reload: string;
}) {
  const t = useTranslate();
  const me = useCredentialsStore((s) => s.credential?.user);
  const { busy, act } = useAction(reload);
  if (!lock) {
    return (
      <button
        type="button"
        className="btn-secondary"
        disabled={busy}
        onClick={() => void act(() => files.lockFile(repo, path))}
      >
        {t('files.lock')}
      </button>
    );
  }
  const mine = lock.owner === me;
  return (
    <button
      type="button"
      className={mine ? 'btn-secondary' : 'btn-danger'}
      disabled={busy}
      onClick={() => {
        if (mine || window.confirm(t('files.confirmForce', [lock.owner]))) {
          void act(() => files.unlockFile(repo, lock.id, !mine));
        }
      }}
    >
      {t(mine ? 'files.unlock' : 'files.forceUnlock')}
    </button>
  );
}
