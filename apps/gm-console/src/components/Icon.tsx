const PATHS = {
  repos: 'M4 6h6l2 3h8v10H4z',
  overview: 'M4 11l8-7 8 7v9h-5v-6H9v6H4z',
  merge:
    'M7 8.5v7M17 15.5c0-5-10-2-10-7M7 8.5a2.5 2.5 0 100-5 2.5 2.5 0 000 5zM7 20.5a2.5 2.5 0 100-5 2.5 2.5 0 000 5zM17 20.5a2.5 2.5 0 100-5 2.5 2.5 0 000 5z',
  members:
    'M9 11a3.5 3.5 0 100-7 3.5 3.5 0 000 7zM3 20c0-4 3-6 6-6s6 2 6 6M16 5a3 3 0 010 6M18 14c2 1 3 3 3 6',
  rules: 'M12 3l8 3v6c0 5-4 8-8 9-4-1-8-4-8-9V6zM8.5 12l2.5 2.5 4.5-5',
  vault: 'M5 11h14v9H5zM8 11V8a4 4 0 018 0v3M12 14.5v2.5',
  settings: 'M4 7h9M17 7h3M4 17h3M11 17h9M15 4.5v5M9 14.5v5',
  user: 'M12 12a4 4 0 100-8 4 4 0 000 8zM4 21c0-5 4-7 8-7s8 2 8 7',
  folder: 'M3 6h7l2 3h9v11H3zM3 11h18',
  file: 'M6 3h8l5 5v13H6zM14 3v5h5',
  image: 'M4 5h16v14H4zM4 16l5-5 4 4 3-3 4 4M15.5 9.5h.01',
  video: 'M3 6h12v12H3zM15 11l6-4v10l-6-4z',
  audio:
    'M9 18V6l11-2v12M9 18a2.5 2.5 0 11-5 0 2.5 2.5 0 015 0zM20 16a2.5 2.5 0 11-5 0 2.5 2.5 0 015 0z',
  model: 'M12 3l8 4.5v9L12 21l-8-4.5v-9zM4 7.5l8 4.5 8-4.5M12 12v9',
  audit: 'M6 3h9l4 4v14H6zM9 11h7M9 15h7M9 7h3',
} as const;

export type IconName = keyof typeof PATHS;

export function Icon({ name }: { name: IconName }) {
  return (
    <svg
      viewBox="0 0 24 24"
      width="20"
      height="20"
      aria-hidden="true"
      className="shrink-0"
      fill="none"
      stroke="currentColor"
      strokeWidth="2.6"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d={PATHS[name]} />
    </svg>
  );
}
