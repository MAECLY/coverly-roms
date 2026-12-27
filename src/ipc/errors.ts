/** Backend failures: the Rust `IpcError` wire shape, localised by code. */

import type { LargeTransferDetail, LibraryBackup } from './types';

/** The backup a `library-corrupt` or `library-newer` error offers. */
export type LibraryBackupRef = Pick<LibraryBackup, 'name' | 'created_at'>;

export const ERROR_CODES = [
  'not-found',
  'not-a-folder',
  'unreadable',
  'no-profile',
  'unknown-profile',
  'no-library',
  'stale-library',
  'superseded',
  'unknown-entry',
  'unknown-child',
  'art-missing',
  'outside-library',
  'art-too-large',
  'io',
  'settings',
  'job-running',
  'no-job',
  'nothing-to-write',
  'stale-job',
  'bad-request',
  'nothing-to-undo',
  'network',
  'source-down',
  'bad-image',
  'write-denied',
  'disk-full',
  'name-invalid',
  'volume-gone',
  'undo-unfinished',
  'undo-in-use',
  'keychain-unavailable',
  'keychain-locked',
  'keychain-denied',
  'keychain-failed',
  'update-offline',
  'update-signature',
  'update-unavailable',
  'update-no-key',
  'update-failed',
  'update-not-ready',
  'art-unreadable',
  'cancelled',
  'no-plan',
  'later-jobs',
  'no-space',
  'no-dedupe-plan',
  'dedupe-plan-changed',
  'keeper-required',
  'quarantine-in-system-folder',
  'large-transfer',
  'extras-changed',
  'extras-newer',
  'extras-refused',
  'library-corrupt',
  'library-newer',
  'library-busy',
  'library-exists',
  'root-invalid',
  'root-has-games',
  'root-mismatch',
  'root-missing',
  'root-ambiguous',
  'source-inside-library',
  'library-inside-source',
  'root-read-only',
  'import-running',
  'location-offline',
  'location-moved',
  'location-online',
  'location-mismatch',
  'location-matches',
  'location-read-only',
  'location-busy',
  'disk-unconfirmed',
  'disk-has-location',
  'structure-exists',
  'bad-field',
  'bad-ext-id',
  'no-game-id',
  'art-store-full',
  'bad-collection-name',
  'collection-exists',
  'bad-rule',
  'system-collection',
  'not-manual',
  'not-smart',
  'unknown-collection',
  'bad-collection-style',
  'unknown-game',
  'import-format',
  'import-expired',
  'undo-expired',
  'bad-shelf',
  'forbidden-dir',
  'bad-tag-name',
  'tag-exists',
  'unknown-tag',
  'too-many-tags',
  'bad-play-value',
  'bad-variant',
  'bad-key',
  'offline',
  'rate-limited',
  'no-ra-account',
  'busy',
  'library-not-empty',
  'export-too-large',
  'file-unreadable',
  'device-not-connected',
  'device-needs-answer',
  'device-incomplete',
  'device-changed',
  'device-choice-changed',
  'device-template-exists',
  'device-is-library',
  'device-not-allowed',
  'device-bad-folder',
  'device-many-missing',
  'device-card-file',
  'device-read-only',
  'device-job-waiting',
  'device-list-lost',
  'device-was-undoing',
  'device-in-use',
  'device-not-ejected',
  'device-disk-stays',
  'unknown',
] as const;

export type ErrorCode = (typeof ERROR_CODES)[number];

export class BackendError extends Error {
  readonly code: ErrorCode;
  readonly detail: string | undefined;
  /** `large-transfer` only: what the decided plan would write (spec D23). */
  readonly largeTransfer: LargeTransferDetail | undefined;
  /** `library-corrupt` and `library-newer` only: the newest backup this
   * version can open, when there is one. */
  readonly backup: LibraryBackupRef | undefined;
  /** `location-matches`: the location whose path to update;
   * `disk-has-location`: the one its disk already has. */
  readonly locationId: string | undefined;
  /** `disk-has-location` only: where that location is. */
  readonly locationPath: string | undefined;

  constructor(
    code: ErrorCode,
    detail?: string,
    largeTransfer?: LargeTransferDetail,
    backup?: LibraryBackupRef,
    locationId?: string,
    locationPath?: string,
  ) {
    super(detail ? `${code}: ${detail}` : code);
    this.name = 'BackendError';
    this.code = code;
    this.detail = detail;
    this.largeTransfer = largeTransfer;
    this.backup = backup;
    this.locationId = locationId;
    this.locationPath = locationPath;
  }
}

function isLargeTransfer(value: unknown): value is LargeTransferDetail {
  if (typeof value !== 'object' || value === null) return false;
  const v = value as Record<string, unknown>;
  return (
    typeof v.bytes === 'number' &&
    typeof v.items === 'number' &&
    typeof v.copies === 'boolean' &&
    (v.free === null || typeof v.free === 'number') &&
    typeof v.volume === 'string' &&
    Array.isArray(v.huge) &&
    typeof v.rest === 'number'
  );
}

function isErrorCode(value: unknown): value is ErrorCode {
  return (
    typeof value === 'string' &&
    (ERROR_CODES as readonly string[]).includes(value)
  );
}

export function toBackendError(e: unknown): BackendError {
  if (e instanceof BackendError) return e;
  if (typeof e === 'object' && e !== null && 'code' in e) {
    const { code, detail } = e as { code: unknown; detail?: unknown };
    if (code === 'large-transfer') {
      // A struct variant: its numbers stay data for the dialog.
      return new BackendError(
        code,
        undefined,
        isLargeTransfer(detail)
          ? {
              bytes: detail.bytes,
              items: detail.items,
              copies: detail.copies,
              free: detail.free,
              volume: detail.volume,
              huge: detail.huge,
              rest: detail.rest,
            }
          : undefined,
      );
    }
    if (code === 'library-corrupt' || code === 'library-newer') {
      // A struct variant: the backup «Restaurar copia» offers.
      const backup =
        typeof detail === 'object' && detail !== null
          ? (detail as { backup?: unknown }).backup
          : undefined;
      const ok =
        typeof backup === 'object' &&
        backup !== null &&
        typeof (backup as LibraryBackupRef).name === 'string' &&
        typeof (backup as LibraryBackupRef).created_at === 'number';
      return new BackendError(
        code,
        undefined,
        undefined,
        ok
          ? {
              name: (backup as LibraryBackupRef).name,
              created_at: (backup as LibraryBackupRef).created_at,
            }
          : undefined,
      );
    }
    if (
      code === 'device-incomplete' ||
      code === 'device-many-missing' ||
      code === 'device-bad-folder'
    ) {
      // Struct variants: a folder is named, and lists and counts stay in
      // the device's own `problem`.
      const folder = (detail as { folder?: unknown } | null)?.folder;
      return new BackendError(
        code,
        typeof folder === 'string' ? folder : undefined,
      );
    }
    if (code === 'device-in-use') {
      // A struct variant: the program, when the system names it.
      const by = (detail as { by?: unknown } | null)?.by;
      return new BackendError(code, typeof by === 'string' ? by : undefined);
    }
    if (
      code === 'extras-refused' ||
      code === 'root-invalid' ||
      code === 'device-not-allowed' ||
      code === 'device-disk-stays' ||
      code === 'device-card-file'
    ) {
      // A struct variant: the kebab reason the UI renders (part D D20).
      const why =
        typeof detail === 'object' && detail !== null
          ? (detail as { why?: unknown }).why
          : detail;
      return new BackendError(code, typeof why === 'string' ? why : undefined);
    }
    if (
      code === 'location-offline' ||
      code === 'location-moved' ||
      code === 'location-online' ||
      code === 'location-matches' ||
      code === 'location-read-only' ||
      code === 'location-busy' ||
      code === 'disk-unconfirmed' ||
      code === 'disk-has-location'
    ) {
      // Struct variants (library A.2): the drive's name, or the path, is
      // what the message names.
      const d =
        typeof detail === 'object' && detail !== null
          ? (detail as {
              volume?: unknown;
              label?: unknown;
              path?: unknown;
              id?: unknown;
            })
          : {};
      const shown = d.volume ?? d.label ?? d.path;
      return new BackendError(
        code,
        typeof shown === 'string' ? shown : undefined,
        undefined,
        undefined,
        typeof d.id === 'string' ? d.id : undefined,
        code === 'disk-has-location' && typeof d.path === 'string'
          ? d.path
          : undefined,
      );
    }
    if (isErrorCode(code)) {
      return new BackendError(
        code,
        detail === undefined || detail === null ? undefined : String(detail),
      );
    }
  }
  return new BackendError(
    'unknown',
    e instanceof Error ? e.message : String(e),
  );
}

/** The i18n key of a backend error. */
export function errorKey(code: ErrorCode): string {
  return `errors.${code}`;
}
