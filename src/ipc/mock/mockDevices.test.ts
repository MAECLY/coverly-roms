import { describe, expect, it } from 'vitest';

import type { DeviceReadEvent } from '../deviceTypes';
import { createMockBackend } from './mockBackend';
import {
  MOCK_DEVICES_SCENARIOS,
  MOCK_NEW_CARD,
  type MockDevicesScenario,
} from './mockDevices';

const make = (devices: MockDevicesScenario) =>
  createMockBackend({ delayMs: 0, storage: null, devices });
const QUERY = {
  status: null,
  todo: null,
  chosen: false,
  there: false,
  system: null,
  text: '',
  by_size: false,
  offset: 0,
  limit: 200,
};

describe('mock devices', () => {
  it('every state of the spec has a scenario', async () => {
    const seen = new Set<string>();
    for (const s of MOCK_DEVICES_SCENARIOS) {
      const b = make(s);
      const { devices, volumes } = await b.listDevices();
      for (const d of devices) {
        seen.add(d.state);
        if (d.question) seen.add(d.question.why);
        if (d.problem) seen.add(d.problem.code);
        if (d.answered) seen.add('answered');
        if (d.games === 0) seen.add('empty');
      }
      if (volumes.some((v) => v.boot)) seen.add('boot');
      const probe = await b.probeDevice(MOCK_NEW_CARD);
      if (probe.refused) seen.add(probe.refused);
      if (probe.looks_like_library) seen.add('looks-like-library');
      if (probe.same_as && !probe.refused) seen.add('same-as');
      if (probe.android) seen.add('android');
      if (probe.same_profile > 0) seen.add('same-profile');
      seen.add(`${probe.profile_ids.length} frontends`);
    }
    for (const want of [
      'connected',
      'offline',
      'needs-answer',
      'reading',
      'alike',
      'changed-a-lot',
      'device-incomplete',
      'device-many-missing',
      'answered',
      'empty',
      'boot',
      'same-id',
      'looks-like-library',
      'same-as',
      'android',
      'same-profile',
      '0 frontends',
      '2 frontends',
    ])
      expect(seen, want).toContain(want);
  });

  it('reads, says so, and gives the table by pages', async () => {
    const b = make('two');
    const events: DeviceReadEvent[] = [];
    await b.onDeviceRead((e) => events.push(e));
    await b.readDevice('dev-1', false);
    await expect.poll(() => events.at(-1)?.finished).toBe(true);
    expect(events[0]!.step).toBe('listing');
    const first = await b.deviceComparison('dev-1', QUERY);
    expect(first.rows).toHaveLength(200);
    const only = await b.deviceComparison('dev-1', {
      ...QUERY,
      status: 'only-library',
      todo: null,
      chosen: false,
    });
    expect(only.total).toBe(first.counts['only-library']);
    await expect(b.readDevice('dev-2', false)).rejects.toMatchObject({
      code: 'device-not-connected',
    });
  });

  it('has no devices without a library', async () => {
    const b = createMockBackend({
      delayMs: 0,
      storage: null,
      library: 'none',
      devices: 'two',
    });
    const view = await b.listDevices();
    expect(view.devices).toEqual([]);
    expect(view.volumes.length).toBeGreaterThan(0);
  });
});
