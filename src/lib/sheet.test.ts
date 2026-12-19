import { describe, expect, it } from 'vitest';

import {
  dateFits,
  qualifierFits,
  validExtId,
  validValue,
  valueText,
} from './sheet';

describe('sheet rules (mirror of Rust)', () => {
  it('checks qualifiers per field', () => {
    expect(qualifierFits('description', 'es')).toBe(true);
    expect(qualifierFits('description', '')).toBe(false);
    expect(qualifierFits('age-rating', 'pegi')).toBe(true);
    expect(qualifierFits('age-rating', 'xx')).toBe(false);
    expect(qualifierFits('developer', 'es')).toBe(false);
  });

  it('reads partial dates with real days', () => {
    expect(dateFits('2003')).toBe(true);
    expect(dateFits('2003-11')).toBe(true);
    expect(dateFits('2004-02-29')).toBe(true);
    expect(dateFits('2003-02-29')).toBe(false);
    expect(dateFits('1969')).toBe(false);
    expect(dateFits('03-11-2003')).toBe(false);
  });

  it('cleans and bounds values', () => {
    expect(
      validValue('genres', '', {
        kind: 'list',
        items: [' Puzzle ', 'puzzle', ''],
      }),
    ).toEqual({ kind: 'list', items: ['Puzzle'] });
    expect(
      validValue('players', '', { kind: 'players', min: 0, max: 2 }),
    ).toBeNull();
    expect(validValue('rating', '', { kind: 'score', score: 101 })).toBeNull();
    expect(validValue('language', '', { kind: 'list', items: ['EN'] })).toEqual(
      {
        kind: 'list',
        items: ['en'],
      },
    );
    expect(validValue('developer', '', { kind: 'text', text: 'x' })).toBeNull();
  });

  it('checks id shapes', () => {
    expect(validExtId('wikidata', 'q42')).toBe('Q42');
    expect(validExtId('wikidata', '42')).toBeNull();
    expect(validExtId('steam', '620')).toBe('620');
    expect(validExtId('steam', '1234567890123')).toBeNull();
    expect(validExtId('store', '9nblggh4r315')).toBe('9NBLGGH4R315');
  });

  it('shows values on one line', () => {
    expect(valueText({ kind: 'players', min: 1, max: 4 })).toBe('1–4');
    expect(valueText({ kind: 'series', name: 'Harbor', number: '2' })).toBe(
      'Harbor 2',
    );
  });
});
