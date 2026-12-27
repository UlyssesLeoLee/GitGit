export type BodyPart =
  { kind: 'text'; text: string } | { kind: 'suggestion'; index: number; text: string };

/**
 * Split a comment into prose and suggestion blocks. The same reading as
 * `suggestions()` in `src/project/mr.rs`: `index` has to name the same
 * block on both sides.
 */
export function splitSuggestions(body: string): BodyPart[] {
  const parts: BodyPart[] = [];
  let prose: string[] = [];
  let index = 0;
  const lines = body.split(/\r?\n/);
  const flush = () => {
    const text = prose.join('\n').trim();
    if (text) parts.push({ kind: 'text', text });
    prose = [];
  };
  for (let i = 0; i < lines.length; i += 1) {
    const open = /^(`{3,})suggestion(?::-(\d+)\+(\d+))?\s*$/.exec(lines[i] ?? '');
    const ticks = open?.[1]?.length ?? 0;
    const reachable = Number(open?.[2] ?? 0) <= 100 && Number(open?.[3] ?? 0) <= 100;
    const end =
      open && reachable
        ? lines.findIndex((l, at) => at > i && /^`+\s*$/.test(l) && l.trimEnd().length >= ticks)
        : -1;
    if (end < 0) {
      prose.push(lines[i] ?? '');
      continue;
    }
    flush();
    parts.push({ kind: 'suggestion', index, text: lines.slice(i + 1, end).join('\n') });
    index += 1;
    i = end;
  }
  flush();
  return parts;
}
