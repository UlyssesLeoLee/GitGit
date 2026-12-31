export type MediaKind = 'image' | 'video' | 'audio' | 'model' | 'pdf' | 'other';

const KINDS: Record<Exclude<MediaKind, 'other'>, string[]> = {
  image: ['png', 'jpg', 'jpeg', 'gif', 'webp', 'avif', 'bmp', 'ico', 'svg'],
  video: ['mp4', 'm4v', 'mov', 'webm', 'ogv', 'mkv'],
  audio: ['mp3', 'wav', 'ogg', 'oga', 'opus', 'flac', 'm4a', 'aac'],
  model: ['glb', 'gltf', 'obj', 'fbx', 'stl', 'ply', '3mf', 'dae'],
  pdf: ['pdf'],
};

export function extensionOf(path: string): string {
  const name = path.slice(path.lastIndexOf('/') + 1);
  const dot = name.lastIndexOf('.');
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : '';
}

/** What a file can be shown as, by its name. */
export function mediaKind(path: string): MediaKind {
  const extension = extensionOf(path);
  const found = Object.entries(KINDS).find(([, list]) => list.includes(extension));
  return (found?.[0] as MediaKind | undefined) ?? 'other';
}

/** `1:02:03.45`, for a position in a film. */
export function formatTime(seconds: number): string {
  if (!Number.isFinite(seconds)) return '—';
  const whole = Math.floor(seconds);
  const pad = (n: number) => String(n).padStart(2, '0');
  const hours = Math.floor(whole / 3600);
  const minutes = Math.floor(whole / 60) % 60;
  const hundredths = Math.floor((seconds - whole) * 100);
  return `${hours ? `${hours}:${pad(minutes)}` : minutes}:${pad(whole % 60)}.${pad(hundredths)}`;
}
