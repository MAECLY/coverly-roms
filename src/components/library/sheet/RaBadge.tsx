import { useEffect, useRef, useState } from 'react';

import { getBackend } from '@/ipc/backend';
import {
  isMissingUrl,
  loadUrl,
  markMissingUrl,
  peekArtUrl,
} from '@/lib/artCache';
import { cn } from '@/lib/utils';

/**
 * One RetroAchievements badge. The window never asks their image host:
 * Coverly reads the image (and keeps it) and hands over the bytes, once the
 * badge is near the screen. Until then, or when it cannot be read, its
 * place is an empty outline with the same name.
 */
export function RaBadge({
  url,
  alt = '',
  earned,
  className,
}: {
  url: string;
  /** Empty when the title is next to it. */
  alt?: string;
  earned?: boolean;
  className?: string;
}) {
  const key = `badge:${url}`;
  const direct = url.startsWith('data:');
  const box = useRef<HTMLSpanElement>(null);
  const [near, setNear] = useState(
    () => typeof IntersectionObserver === 'undefined',
  );
  const [, setLoaded] = useState(0);
  const src = direct ? url : peekArtUrl(key);
  const wanted = src === null && !isMissingUrl(key);

  useEffect(() => {
    if (!wanted || near || !box.current) return;
    const seen = new IntersectionObserver(
      (entries) => entries.some((e) => e.isIntersecting) && setNear(true),
      { rootMargin: '120px' },
    );
    seen.observe(box.current);
    return () => seen.disconnect();
  }, [wanted, near]);

  useEffect(() => {
    if (!wanted || !near) return;
    let live = true;
    loadUrl(key, async () => {
      const bytes = await (await getBackend()).achievementBadge(url);
      return new Blob([bytes], { type: 'image/png' });
    })
      // Not asked again while the app is open: a badge is a decoration.
      .catch(() => markMissingUrl(key))
      .finally(() => {
        if (live) setLoaded((n) => n + 1);
      });
    return () => {
      live = false;
    };
  }, [wanted, near, key, url]);

  if (src !== null)
    return (
      <img
        src={src}
        alt={alt}
        title={alt || undefined}
        className={cn('ra-badge', className)}
        data-earned={earned}
        draggable={false}
      />
    );
  return (
    <span
      ref={box}
      {...(alt ? { role: 'img', 'aria-label': alt } : { 'aria-hidden': true })}
      title={alt || undefined}
      className={cn('ra-badge ra-badge--empty', className)}
      data-earned={earned}
    />
  );
}
