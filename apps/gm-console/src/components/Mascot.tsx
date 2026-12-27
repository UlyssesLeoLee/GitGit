export type Mood = 'hero' | 'idle' | 'oops';

/**
 * Captain Merge: a robot whose antenna is a small commit graph. Drawn for
 * this project; flat colours with one hard shadow, like the rest of the UI.
 */
export function Mascot({ mood = 'hero', size = 200 }: { mood?: Mood; size?: number }) {
  const hero = mood === 'hero';
  return (
    <svg
      viewBox="0 0 240 240"
      width={size}
      height={size}
      aria-hidden="true"
      stroke="#14112b"
      strokeWidth="5"
      strokeLinejoin="round"
      strokeLinecap="round"
    >
      {/* cape */}
      <path
        d={
          hero
            ? 'M84 132 C44 146 20 184 8 226 L62 210 L96 228 L150 216 L182 230 L160 138 Z'
            : 'M84 132 C62 160 54 196 50 228 L88 218 L120 230 L152 218 L190 228 C186 196 178 160 156 132 Z'
        }
        fill="#f0382b"
      />
      <path
        d={
          hero
            ? 'M84 150 C62 168 48 192 40 216 L62 210 L96 228 L112 224 L98 150 Z'
            : 'M88 150 C76 174 70 200 68 223 L88 218 L108 226 L104 150 Z'
        }
        fill="#b31f1e"
        stroke="none"
      />
      {/* legs */}
      <path d="M98 190 V222 H82 Q80 232 90 232 H112 V190 Z" fill="#2b50e0" />
      <path d="M128 190 V232 H150 Q160 232 158 222 H142 V190 Z" fill="#1b3391" />
      {/* arm on the hip */}
      <path d="M88 144 C62 150 56 172 80 182" fill="none" strokeWidth="19" />
      <path d="M88 144 C62 150 56 172 80 182" fill="none" stroke="#7391ff" strokeWidth="10" />
      {/* the other one: a fist in the air, or a shrug */}
      <path d={hero ? 'M152 146 L196 96' : 'M152 146 L192 158'} fill="none" strokeWidth="19" />
      <path
        d={hero ? 'M152 146 L196 96' : 'M152 146 L192 158'}
        fill="none"
        stroke="#7391ff"
        strokeWidth="10"
      />
      <circle cx={hero ? 201 : 198} cy={hero ? 86 : 154} r="16" fill="#ffd21f" />
      <path
        d={hero ? 'M194 82 H209 M194 90 H209' : 'M194 150 L206 146 M195 157 L208 154'}
        strokeWidth="3.5"
      />
      {/* body */}
      <rect x="82" y="128" width="76" height="70" rx="18" fill="#3f66f5" />
      <path
        d="M130 130 H142 Q156 130 156 146 V180 Q156 196 140 196 H112 Q134 176 130 130 Z"
        fill="#213fb6"
        stroke="none"
      />
      <rect x="82" y="128" width="76" height="70" rx="18" fill="none" />
      <circle cx="118" cy="162" r="20" fill="#ffd21f" />
      <path d="M112 173 V151 M112 166 Q125 166 125 155" fill="none" strokeWidth="4" />
      <g fill="#14112b" stroke="none">
        <circle cx="112" cy="150" r="4.5" />
        <circle cx="112" cy="174" r="4.5" />
        <circle cx="125" cy="153" r="4.5" />
      </g>
      {/* antenna */}
      <path d="M118 48 V18 M118 36 Q142 36 142 24" fill="none" />
      <circle cx="118" cy="15" r="8" fill="#ffd21f" />
      <circle cx="143" cy="20" r="8" fill="#4bdd90" />
      {/* ears and head */}
      <rect x="46" y="74" width="20" height="32" rx="8" fill="#ffd21f" />
      <rect x="172" y="74" width="20" height="32" rx="8" fill="#f0a000" />
      <rect x="58" y="46" width="122" height="84" rx="32" fill="#f3f6ff" />
      <path
        d="M150 48 Q178 50 178 80 V98 Q178 128 146 128 H94 Q160 118 150 48 Z"
        fill="#b3c1ec"
        stroke="none"
      />
      <rect x="58" y="46" width="122" height="84" rx="32" fill="none" />
      <path d="M74 72 Q78 60 92 58" fill="none" stroke="#fff" strokeWidth="6" />
      {/* visor */}
      <path
        d="M72 80 Q72 68 86 68 H152 Q166 68 166 80 Q166 104 146 104 Q130 104 119 95 Q108 104 92 104 Q72 104 72 80 Z"
        fill="#14112b"
      />
      <g stroke="none" fill="#7df9ff">
        {mood === 'oops' ? (
          <path
            d="M84 76 L102 94 M102 76 L84 94 M136 76 L154 94 M154 76 L136 94"
            stroke="#ff6a58"
            strokeWidth="6"
          />
        ) : mood === 'idle' ? (
          <path d="M82 88 H104 M134 88 H156" stroke="#7df9ff" strokeWidth="6" />
        ) : (
          <>
            <path d="M82 76 L106 86 Q98 97 88 94 Q81 90 82 76 Z" />
            <path d="M156 76 L132 86 Q140 97 150 94 Q157 90 156 76 Z" />
          </>
        )}
      </g>
      <path
        d={
          mood === 'oops'
            ? 'M106 119 Q119 109 132 119'
            : mood === 'idle'
              ? 'M110 116 H128'
              : 'M102 112 Q119 126 136 112'
        }
        fill="none"
        strokeWidth="4"
      />
    </svg>
  );
}
