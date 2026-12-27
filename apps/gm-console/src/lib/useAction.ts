import { useState } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { useTranslate } from '@/i18n/runtime';
import { useToastsStore } from '@/stores/toasts';

/**
 * Runs a change, then reloads the queries under `key`. A refusal becomes a
 * toast. `act` answers whether the change was made.
 */
export function useAction(key: string) {
  const t = useTranslate();
  const client = useQueryClient();
  const push = useToastsStore((s) => s.push);
  const [busy, setBusy] = useState(false);
  const act = async (change: () => Promise<unknown>): Promise<boolean> => {
    setBusy(true);
    try {
      await change();
      await client.invalidateQueries({ queryKey: [key] });
      return true;
    } catch (error) {
      push('error', error instanceof Error ? error.message : t('app.states.error'));
      return false;
    } finally {
      setBusy(false);
    }
  };
  return { busy, act };
}
