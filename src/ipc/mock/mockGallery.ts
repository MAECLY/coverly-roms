/**
 * The art gallery in the browser mock (art slots spec §7): SteamGridDB-like
 * images for every type, pages, styles, the game list and the scenarios
 * `?mockSgdb=empty|offline|no-key`. Pure helpers; `mockJobs.ts` keeps the
 * state.
 */
import type {
  ArtImage,
  CandidateView,
  EntryView,
  Media,
  SgdbGameView,
} from '../types';
import { escapeXml } from './svg';

export type MockSgdbScenario = 'empty' | 'offline' | 'no-key' | null;

/** `?mockSgdb=` in the browser (null in tests and by default). */
export function readMockSgdb(): MockSgdbScenario {
  if (typeof window === 'undefined') return null;
  const v = new URLSearchParams(window.location.search).get('mockSgdb');
  return v === 'empty' || v === 'offline' || v === 'no-key' ? v : null;
}

/** The SteamGridDB styles of each type, in the API's spelling. */
export const MOCK_STYLES: Record<Media, readonly string[]> = {
  cover: ['alternate', 'blurred', 'white_logo', 'material', 'no_logo'],
  'cover-wide': ['alternate', 'blurred', 'white_logo', 'material', 'no_logo'],
  'cover-square': ['alternate', 'material', 'no_logo'],
  background: ['alternate', 'blurred', 'material'],
  logo: ['official', 'white', 'black', 'custom'],
  icon: ['official', 'custom'],
  screenshot: [],
  title: [],
  marquee: [],
  'box-back': [],
  'box-spine': [],
  'box-3d': [],
  physical: [],
  bezel: [],
};

/** The size the source reports for each type. */
export const MEDIA_SIZES: Record<Media, [number, number]> = {
  cover: [600, 900],
  'cover-wide': [920, 430],
  'cover-square': [1024, 1024],
  background: [1920, 620],
  logo: [800, 310],
  icon: [256, 256],
  screenshot: [640, 480],
  title: [640, 480],
  marquee: [1280, 360],
  'box-back': [720, 1024],
  'box-spine': [120, 1024],
  'box-3d': [800, 1024],
  physical: [1024, 1024],
  bezel: [1920, 1080],
};

/** Images per page (page 0 is the first). */
const PER_PAGE = [12, 8, 4, 0];

const AUTHORS = ['Pixel Smith', 'ArtHound', 'nimbus', 'Lumen', 'Kestrel'];

const title = (name: string) =>
  name.replace(/\s*[([][^)\]]*[)\]]/g, '').trim() || name;

/** The mock SteamGridDB game of an entry. */
export const mockGameId = (e: EntryView) => 1000 + e.id;

/**
 * SteamGridDB images of `e` for `media`, page `page` (0–3), optionally one
 * style. Indices start at `start`. One animated image on page 0 when
 * `animated` is on.
 */
export function mockSgdbAssets(
  e: EntryView,
  media: Media,
  page: number,
  style: string | undefined,
  start: number,
  animated: boolean,
  game = mockGameId(e),
): CandidateView[] {
  const styles = MOCK_STYLES[media];
  if (styles.length === 0) return [];
  const n = PER_PAGE[page] ?? 0;
  const [w, h] = MEDIA_SIZES[media];
  const out: CandidateView[] = [];
  for (let i = 0; i < n; i++) {
    const k = page * 20 + i;
    const s = style ?? styles[(e.id + k) % styles.length]!;
    const up = Math.max(0, 40 - k * 3 + (e.id % 5));
    out.push({
      index: start + out.length,
      source: 'steamgriddb',
      name: title(e.name),
      regions: [],
      kind: 'title-exact',
      score: 95,
      confidence: 0.95,
      votes: { up, down: k % 4 === 3 ? 2 : 0 },
      origin: `game ${game} · grid ${game * 100 + k}`,
      asset_id: game * 100 + k,
      reason: null,
      has_thumb: true,
      style: s,
      size: [w, h],
      ...(animated && page === 0 && i === 2 ? { animated: true } : {}),
      author: AUTHORS[(e.id + k) % AUTHORS.length]!,
      ...(media === 'logo' ? { language: k % 5 === 4 ? 'ja' : 'en' } : {}),
    });
  }
  return out;
}

/** The SteamGridDB games the «No es este juego» list shows. */
export function mockSgdbGames(
  e: EntryView,
  query: string | undefined,
  current: number,
): SgdbGameView[] {
  const t = query?.trim() || title(e.name);
  return [
    { id: mockGameId(e), name: t, year: 1994, verified: true },
    { id: 5000 + e.id, name: `${t} Remastered`, year: 2019, verified: true },
    { id: 9000 + e.id, name: `${t} (fan port)`, year: null, verified: false },
  ].map((g) => ({ ...g, current: g.id === current }));
}

/** A placeholder of the type's shape (logos on a transparent ground). */
export function mockShapeImage(
  label: string,
  media: Media,
  hue: number,
  animated = false,
): ArtImage {
  const [w0, h0] = MEDIA_SIZES[media];
  const scale = 360 / Math.max(w0, h0);
  const [w, h] = [Math.round(w0 * scale), Math.round(h0 * scale)];
  const text = escapeXml(label.length > 32 ? `${label.slice(0, 31)}…` : label);
  const ground =
    media === 'logo'
      ? ''
      : `<rect width="100%" height="100%" fill="hsl(${hue} 38% 34%)"/>`;
  const ink = media === 'logo' ? `hsl(${hue} 60% 45%)` : '#fff';
  const pulse = animated
    ? `<circle cx="${w - 14}" cy="14" r="5" fill="#fff"><animate attributeName="opacity" values="1;0.2;1" dur="1.4s" repeatCount="indefinite"/></circle>`
    : '';
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">` +
    ground +
    `<text x="50%" y="50%" fill="${ink}" font-family="system-ui" font-weight="600" font-size="${Math.max(11, Math.round(h / 9))}" text-anchor="middle" dominant-baseline="middle">${text}</text>` +
    pulse +
    `</svg>`;
  return { bytes: new TextEncoder().encode(svg), mime: 'image/svg+xml' };
}
