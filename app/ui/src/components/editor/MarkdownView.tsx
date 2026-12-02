import { memo, type ReactNode } from 'react';
import ReactMarkdown, { type Components } from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { api, errorMessage } from '@/lib/api';
import { S } from '@/lib/strings';
import { toast } from '@/stores/toasts';
import { RoughCheckbox } from '@/components/sketch/rough';

const SAFE_LINK = /^(https?:|mailto:)/i;

function openLink(href: string | undefined) {
  if (!href || !SAFE_LINK.test(href)) return;
  api.openUrl(href).catch((e) => toast({ title: S.common.openLinkFailed, description: errorMessage(e), variant: 'error' }));
}

const heading = (Tag: 'h1' | 'h2' | 'h3' | 'h4') =>
  function Heading({ children }: { children?: ReactNode }) {
    return (
      <Tag>
        <span>{children}</span>
      </Tag>
    );
  };

const components: Components = {
  a: ({ href, children }) => (
    <a
      href={href}
      onClick={(e) => {
        e.preventDefault();
        e.stopPropagation();
        openLink(href);
      }}
      title={href}
    >
      {children}
    </a>
  ),
  h1: heading('h1'),
  h2: heading('h2'),
  h3: heading('h3'),
  h4: heading('h4'),
  h5: heading('h4'),
  h6: heading('h4'),
  input: ({ type, checked }) => (type === 'checkbox' ? <RoughCheckbox checked={!!checked} className="mt-1 text-ink" /> : null),
};

/** Rendered markdown in the "prose" style. GFM (tables, task lists, autolinks); raw HTML is dropped. */
export const MarkdownView = memo(function MarkdownView({ source }: { source: string }) {
  return (
    <div className="prose-sketch">
      <ReactMarkdown remarkPlugins={[remarkGfm]} skipHtml components={components}>
        {source}
      </ReactMarkdown>
    </div>
  );
});
