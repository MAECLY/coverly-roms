import { ImageOff } from 'lucide-react';
import type { FocusEventHandler, ReactNode } from 'react';

import { useT } from '@/i18n/useT';
import type { ShownImage } from '@/lib/images';
import { cn } from '@/lib/utils';

import { useThumb } from './useThumb';

/** One image as a button that opens it: its whole shape, on a tinted
 * ground when it has transparency. */
export function ImageTile({
  generation,
  image,
  width,
  height,
  current,
  onFocus,
  onOpen,
  children,
}: {
  generation: number;
  image: ShownImage;
  width: number;
  height: number;
  /** The one the Tab key reaches. */
  current: boolean;
  onFocus: FocusEventHandler;
  onOpen(): void;
  /** What shows over it with the pointer or the focus. */
  children?: ReactNode;
}) {
  const t = useT();
  const url = useThumb(generation, image.entry, image.slot);
  return (
    <button
      type="button"
      className={cn('image-tile', `image-tile--${image.slot}`)}
      style={{ width, height }}
      data-image={image.key}
      tabIndex={current ? 0 : -1}
      aria-label={t('images.tile', {
        type: t(`art.media.${image.slot}`),
        game: image.title,
      })}
      onFocus={onFocus}
      onClick={onOpen}
    >
      {url && <img src={url} alt="" draggable={false} />}
      {url === null && (
        <ImageOff aria-hidden className="size-5 text-cr-text-secondary" />
      )}
      {children}
    </button>
  );
}
