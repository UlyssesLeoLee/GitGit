/** Light and shade of one flat colour each. */
const TONES: readonly (readonly [string, string])[] = [
  ['#ff6a58', '#d93525'],
  ['#ffd21f', '#f0a000'],
  ['#4bdd90', '#17a55b'],
  ['#58b4ff', '#2476db'],
  ['#b48bff', '#7a48e0'],
  ['#ff8fc7', '#dd4c94'],
];

/**
 * A letter tile for a repository or a person. The name is always next to
 * it, so it is hidden from screen readers.
 */
export function Avatar({
  name,
  round,
  size = 40,
}: {
  name: string;
  round?: boolean;
  size?: number;
}) {
  let hash = 0;
  for (const c of name) hash = (hash * 31 + (c.codePointAt(0) ?? 0)) >>> 0;
  const [light, shade] = TONES[hash % TONES.length] ?? ['#fff', '#ccc'];
  return (
    <span
      aria-hidden="true"
      data-letter={([...name][0] ?? '?').toUpperCase()}
      className="ink inline-grid shrink-0 place-items-center font-black text-ink before:content-[attr(data-letter)]"
      style={{
        width: size,
        height: size,
        fontSize: size * 0.46,
        borderRadius: round ? '50%' : '28% 34% 26% 36%',
        background: `linear-gradient(135deg, ${light} 0 58%, ${shade} 58%)`,
      }}
    />
  );
}
