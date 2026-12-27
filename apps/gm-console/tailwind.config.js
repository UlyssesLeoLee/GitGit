/** @type {import('tailwindcss').Config} */
export default {
  content: ['./index.html', './src/**/*.{ts,tsx}'],
  darkMode: 'class',
  theme: {
    extend: {
      // Comic print colours. `slate` is replaced rather than joined by a
      // second neutral, so every surface in the app shares one ink.
      colors: {
        ink: '#14112b',
        hero: {
          yellow: '#ffd21f',
          red: '#f0382b',
          blue: '#2b50e0',
          green: '#1fb866',
        },
        slate: {
          50: '#f3f6ff',
          100: '#e5ebfb',
          200: '#c8d2ee',
          300: '#a4b1d8',
          400: '#a9b2da',
          500: '#565e86',
          600: '#434a70',
          700: '#3d3780',
          800: '#332c6c',
          900: '#241f52',
          950: '#151130',
        },
        brand: {
          50: '#e8eeff',
          100: '#d3ddff',
          200: '#a9bcff',
          300: '#8ea8ff',
          400: '#7391ff',
          500: '#3f66f5',
          600: '#2b50e0',
          700: '#213fb6',
          800: '#1b3391',
          900: '#17296f',
        },
      },
      fontFamily: {
        sans: ['Inter', 'system-ui', '-apple-system', 'Segoe UI', 'sans-serif'],
        mono: ['JetBrains Mono', 'Consolas', 'Menlo', 'monospace'],
        // Bangers has capitals only: for our own labels, never for a name
        // somebody typed.
        comic: ['Bangers', 'Microsoft YaHei UI', 'PingFang SC', 'Noto Sans SC', 'sans-serif'],
      },
      animation: {
        'fade-in': 'fadeIn 0.2s ease-out',
        'slide-up': 'popIn 0.25s cubic-bezier(0.2, 1.6, 0.4, 1)',
        burst: 'burst 1.1s steps(8) infinite',
      },
      keyframes: {
        fadeIn: {
          '0%': { opacity: '0' },
          '100%': { opacity: '1' },
        },
        popIn: {
          '0%': { opacity: '0', transform: 'scale(0.8) rotate(-3deg)' },
          '100%': { opacity: '1', transform: 'scale(1) rotate(0)' },
        },
        burst: {
          '0%': { transform: 'rotate(0)' },
          '100%': { transform: 'rotate(360deg)' },
        },
      },
    },
  },
  plugins: [],
};
