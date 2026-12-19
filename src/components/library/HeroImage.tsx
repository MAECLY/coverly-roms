import { useState, type CSSProperties } from 'react';

/** The tallest band «Enteros» gives a background (taller images letterbox). */
const TALLEST = 16 / 9;

/**
 * A game's background band with its logo bottom-left (art slots D21),
 * shared by the panel and the full sheet. «Enteros» (`crop` off) shows the
 * whole image, the band taking its ratio up to 16:9; «Recortados a 16:9»
 * shows its centre at 16:9. Decorative: `aria-hidden`.
 */
export function HeroImage({
  background,
  logo,
  hasLogo,
  crop,
  still,
  variant = 'panel',
}: {
  background: string | null;
  logo: string | null;
  /** The game has a logo (the scrim waits for it, not for its bytes). */
  hasLogo: boolean;
  crop: boolean;
  still: boolean;
  variant?: 'panel' | 'sheet';
}) {
  // The loaded background's width / height, for the whole-image band.
  const [ratio, setRatio] = useState<number | null>(null);
  const style =
    !crop && ratio
      ? ({ '--hero-ratio': Math.max(ratio, TALLEST) } as CSSProperties)
      : undefined;
  return (
    <div
      className={
        variant === 'sheet' ? 'drawer-hero game-sheet__hero' : 'drawer-hero'
      }
      aria-hidden="true"
      data-panel-section={variant === 'panel' ? 'hero' : undefined}
      data-motion={still ? 'still' : 'play'}
      data-fit={crop ? 'crop-16x9' : 'contain'}
      style={style}
      data-logo={hasLogo || undefined}
    >
      {background && (
        <img
          className="drawer-hero__bg"
          src={background}
          alt=""
          draggable={false}
          onLoad={(e) => {
            const { naturalWidth: w, naturalHeight: h } = e.currentTarget;
            setRatio(w > 0 && h > 0 ? w / h : null);
          }}
        />
      )}
      {hasLogo && logo && (
        <img
          className="drawer-hero__logo"
          src={logo}
          alt=""
          draggable={false}
        />
      )}
    </div>
  );
}
