import { describe, expect, it } from 'vitest';

import { translate } from '@/i18n/core';

import { BackendError, ERROR_CODES, errorKey, toBackendError } from './errors';

describe('backend errors', () => {
  it('maps the Rust wire shape', () => {
    const e = toBackendError({ code: 'not-found', detail: '/x' });
    expect(e).toBeInstanceOf(BackendError);
    expect(e.code).toBe('not-found');
    expect(e.detail).toBe('/x');
  });

  it('keeps numeric details as text and unit variants without detail', () => {
    expect(toBackendError({ code: 'unknown-entry', detail: 5 }).detail).toBe(
      '5',
    );
    expect(toBackendError({ code: 'no-library' }).detail).toBeUndefined();
  });

  it('keeps the numbers of a large-transfer refusal as data', () => {
    const detail = {
      bytes: 187_420_000_000,
      items: 3,
      copies: true,
      free: null,
      volume: 'TinyExt',
      huge: [
        {
          item: 4,
          name: 'CUSA00900',
          system: 'ps4',
          bytes: 61_000_000_000,
          extract: false,
          followers: [5],
        },
      ],
      rest: 126_420_000_000,
    };
    const e = toBackendError({ code: 'large-transfer', detail });
    expect(e.code).toBe('large-transfer');
    expect(e.largeTransfer).toEqual(detail);
    // Never "[object Object]" in a message.
    expect(e.detail).toBeUndefined();
    expect(toBackendError(e)).toBe(e);
    expect(
      toBackendError({ code: 'large-transfer', detail: 'x' }).largeTransfer,
    ).toBeUndefined();
    expect(
      new BackendError('large-transfer', undefined, detail).largeTransfer,
    ).toEqual(detail);
  });

  it('keeps the kebab reason of an extras refusal as its detail (part D)', () => {
    const e = toBackendError({
      code: 'extras-refused',
      detail: { why: 'tags-too-many' },
    });
    expect([e.code, e.detail]).toEqual(['extras-refused', 'tags-too-many']);
    expect(toBackendError({ code: 'extras-changed' }).detail).toBeUndefined();
    // Never "[object Object]", whatever the shape.
    expect(
      toBackendError({ code: 'extras-refused', detail: { x: 1 } }).detail,
    ).toBeUndefined();
  });

  it('turns anything else into an unknown error', () => {
    expect(toBackendError('boom').code).toBe('unknown');
    expect(toBackendError(new Error('bad')).detail).toBe('bad');
    expect(toBackendError({ code: 'made-up' }).code).toBe('unknown');
  });

  it.each(ERROR_CODES)('%s has a message in both languages', (code) => {
    expect(translate('en', errorKey(code))).not.toBe(errorKey(code));
    expect(translate('es', errorKey(code))).not.toBe(errorKey(code));
  });
});

describe('location errors (library A.2)', () => {
  it('name the drive from the struct detail', () => {
    expect(
      toBackendError({
        code: 'location-offline',
        detail: { volume: 'TinyExt' },
      }).detail,
    ).toBe('TinyExt');
    expect(
      toBackendError({
        code: 'location-matches',
        detail: { id: 'r2', label: 'TinyExt' },
      }).detail,
    ).toBe('TinyExt');
    expect(toBackendError({ code: 'structure-exists' }).code).toBe(
      'structure-exists',
    );
  });
});
