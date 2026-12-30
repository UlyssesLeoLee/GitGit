const here = (repo: string) => `/repos/${encodeURIComponent(repo)}/files`;

export function filesLink(repo: string, ref: string, path: string): string {
  return `${here(repo)}?${new URLSearchParams({ ref, path })}`;
}

export function fileLink(repo: string, ref: string, path: string): string {
  return `${here(repo)}/view?${new URLSearchParams({ ref, path })}`;
}
