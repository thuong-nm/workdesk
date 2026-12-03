import { memo, type ReactNode } from 'react';
import ReactMarkdown, { type Components, type ExtraProps } from 'react-markdown';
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

/** Where a block starts and ends in the source (the editor puts the caret where you clicked). */
const at = (node: ExtraProps['node']) => ({ 'data-md-start': node?.position?.start.offset, 'data-md-end': node?.position?.end.offset });

const heading = (Tag: 'h1' | 'h2' | 'h3' | 'h4') =>
  function Heading({ children, node }: { children?: ReactNode } & ExtraProps) {
    return (
      <Tag {...at(node)}>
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
  p: ({ node, ...props }) => <p {...props} {...at(node)} />,
  li: ({ node, ...props }) => <li {...props} {...at(node)} />,
  pre: ({ node, ...props }) => <pre {...props} {...at(node)} />,
  blockquote: ({ node, ...props }) => <blockquote {...props} {...at(node)} />,
  tr: ({ node, ...props }) => <tr {...props} {...at(node)} />,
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
