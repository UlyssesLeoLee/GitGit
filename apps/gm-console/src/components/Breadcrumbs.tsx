import { Fragment } from 'react';
import { Link, useParams } from 'react-router-dom';
import { useTranslate } from '@/i18n/runtime';

/** Where a page is. The last step is the page itself and is not a link. */
export function Breadcrumbs({ trail }: { trail: { label: string; to?: string }[] }) {
  return (
    <ol className="flex min-w-0 items-center gap-2 text-sm font-bold">
      {trail.map((step, i) => (
        <Fragment key={i}>
          {i > 0 ? (
            <li aria-hidden="true" className="hidden text-slate-500 dark:text-slate-400 sm:block">
              ›
            </li>
          ) : null}
          <li
            className={i === trail.length - 1 ? 'truncate' : 'hidden truncate sm:block'}
            aria-current={i === trail.length - 1 ? 'page' : undefined}
          >
            {step.to ? (
              <Link to={step.to} className="text-brand-700 hover:underline dark:text-brand-200">
                {step.label}
              </Link>
            ) : (
              step.label
            )}
          </li>
        </Fragment>
      ))}
    </ol>
  );
}

/** The trail of a page inside a repository; `page` is a message key. */
export function RepoCrumbs({ page }: { page?: string }) {
  const t = useTranslate();
  const { name = '', iid } = useParams<{ name: string; iid: string }>();
  const base = `/repos/${encodeURIComponent(name)}`;
  const trail: { label: string; to?: string }[] = [
    { label: t('nav.repository'), to: '/' },
    { label: name, to: page ? base : undefined },
  ];
  if (page) {
    trail.push({ label: t(page), to: iid ? `${base}/merge_requests` : undefined });
    if (iid) trail.push({ label: `!${iid}` });
  }
  return <Breadcrumbs trail={trail} />;
}
