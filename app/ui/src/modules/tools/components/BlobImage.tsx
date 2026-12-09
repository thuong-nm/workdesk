import { useEffect, useRef } from 'react';

/**
 * An image from a blob, through an object URL made for as long as it is shown (set on the element, so no render waits
 * for it) and revoked after. A `blob:` URL is allowed by the CSP's `img-src`, and an SVG shown this way runs no script.
 */
export function BlobImage({ blob, alt, className }: { blob: Blob; alt: string; className?: string }) {
  const ref = useRef<HTMLImageElement>(null);
  useEffect(() => {
    const img = ref.current;
    if (!img) return;
    const url = URL.createObjectURL(blob);
    img.src = url;
    return () => {
      img.removeAttribute('src');
      URL.revokeObjectURL(url);
    };
  }, [blob]);
  return <img ref={ref} alt={alt} className={className} />;
}
