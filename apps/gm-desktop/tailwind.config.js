/** @type {import('tailwindcss').Config} */
export default {
  content: ['./index.html', './src/**/*.{svelte,ts}'],
  darkMode: ['class', '[data-theme="dark"]', '[data-theme="auto"]'],
  theme: {
    extend: {
      colors: {
        // ── the comic ink ────────────────────────────────────────────────
        // `[FACT]` The ink is the LINE, and it flips with the theme: near
        // black on newsprint, cream on the night page. It is a CSS
        // variable rather than a fixed colour so that one `border-ink`
        // draws a visible outline on both pages.
        ink: {
          DEFAULT: 'rgb(var(--ink-rgb) / <alpha-value>)',
          soft: 'rgb(var(--ink-soft-rgb) / <alpha-value>)',
        },
        // ── the flat spot colours ────────────────────────────────────────
        // `[FACT]` A comic is printed in a few flat inks, not in a
        // gradient. These four are the spot colours; `green` is the
        // deep one, chosen so that white text on it clears the contrast
        // bar (the brand's #22c55e does not, on cream paper).
        spot: {
          red: '#d8402f',
          blue: '#2a5db0',
          yellow: '#f0b429',
          cyan: '#1791a8',
          green: '#15803d',
        },
        // Accent: gitgit's own brand seed (`#22c55e` — slipstream
        // green). The hover / active states follow the same scale.
        accent: {
          50: '#f0fdf4',
          100: '#dcfce7',
          500: '#22c55e',
          600: '#16a34a',
          700: '#15803d',
        },
        // ── the neutral ramp ─────────────────────────────────────────────
        // `[FACT]` Every neutral surface in this app speaks `slate`: the
        // sidebar, the cards, the borders, the muted text. Remapping
        // THIS ONE ramp onto the comic's paper→ink range restyles the
        // whole shell at once; renaming every usage would be a
        // several-hundred-line diff with no other benefit.
        //
        // `[FACT]` The ramp is WARM, not cool: a comic is printed on
        // newsprint, and a cold grey page with a comic outline on it
        // reads as a bug rather than as a style.
        slate: {
          50: '#faf5e8',
          100: '#f3ead6',
          200: '#e8dcc0',
          300: '#d6c39d',
          400: '#ab9878',
          500: '#83735a',
          600: '#61543f',
          700: '#463b2c',
          800: '#2f281f',
          900: '#1d1811',
        },
      },
      fontFamily: {
        // System stack — avoids bundling web fonts into the desktop
        // shell (Tauri's WebView already has access to the OS fonts).
        sans: ['system-ui', 'Segoe UI', 'PingFang SC', 'Microsoft YaHei', 'sans-serif'],
        mono: ['ui-monospace', 'Cascadia Code', 'Consolas', 'monospace'],
      },
      boxShadow: {
        // `[FACT]` A comic's shadow is a SOLID OFFSET BLOCK, not a blur.
        // The colour comes from the theme variable so the block is ink
        // on the light page and cream on the dark one.
        ink: 'var(--shadow-ink)',
        'ink-sm': 'var(--shadow-ink-sm)',
      },
    },
  },
  plugins: [],
};
