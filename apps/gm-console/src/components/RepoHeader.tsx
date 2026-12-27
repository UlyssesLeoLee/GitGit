import { Avatar } from './Avatar';

/** A repository's name. Its pages are in the sidebar. */
export function RepoHeader({ name, titleId }: { name: string; titleId?: string }) {
  return (
    <header className="flex items-center gap-4">
      <Avatar name={name} size={56} />
      <h1 id={titleId} className="comic-name min-w-0 break-words pl-1">
        {name}
      </h1>
    </header>
  );
}
