import { createContext, useContext } from 'react';
import type { MergeRequest } from '@/api/projects';

export interface MrContextValue {
  repo: string;
  mr: MergeRequest;
  busy: boolean;
  /** Run a change, show its result, and report whether it worked. */
  act: (change: () => Promise<MergeRequest>, done?: string) => Promise<boolean>;
}

export const MrContext = createContext<MrContextValue | null>(null);

export function useMr(): MrContextValue {
  const value = useContext(MrContext);
  if (!value) throw new Error('useMr outside of a merge request');
  return value;
}
