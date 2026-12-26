/**
 * The templates of the mock's devices (devices spec V26): the ones of
 * Coverly and the ones that are saved, as the core does them.
 */
import type { DeviceTake, DeviceTemplates } from '../deviceTypes';
import { BackendError } from '../errors';
import { resolve, setPart, type MockRules } from './mockDeviceRules';

type Template = Omit<DeviceTemplates['templates'][number], 'changes'>;

const FOUR = ['updates', 'dlc', 'art', 'demo'];
const builtIn = (id: string, name: string, takes: DeviceTake[]): Template => ({
  id,
  name,
  built_in: true,
  parts: FOUR.map((p, i) => [p, takes[i]!]),
});
const COVERLY = [
  builtIn('minimal', 'Minimal', ['no', 'no', 'no', 'no']),
  builtIn('small-card', 'Small card', ['latest', 'no', 'all', 'no']),
  builtIn('full', 'Full', ['latest', 'all', 'all', 'all']),
];

/** What the app calls them in Spanish. */
const SPANISH = ['mínimo', 'poca tarjeta', 'completo'];

export class MockTemplates {
  private saved: Template[] = [];
  private next = 1;

  offers(rules: MockRules, games: ReadonlySet<string>): DeviceTemplates {
    const says = (own: ReadonlyMap<string, unknown>) =>
      FOUR.some((p) => own.has(p));
    return {
      templates: [...COVERLY, ...this.saved].map((t) => ({
        ...t,
        changes: t.parts
          .map(([part, after]) => ({
            part,
            before: resolve(rules, null, part).take,
            after,
          }))
          .filter((c) => c.before !== c.after),
      })),
      exceptions: {
        systems: [...rules.systems]
          .filter(([, own]) => says(own))
          .map(([id]) => id)
          .sort(),
        games: [...rules.games].filter(
          ([id, own]) => games.has(id) && (says(own.parts) || own.items.size),
        ).length,
      },
    };
  }

  apply(rules: MockRules, id: string, dropExceptions: boolean): void {
    const found = [...COVERLY, ...this.saved].find((t) => t.id === id);
    if (!found) throw new BackendError('bad-request', 'unknown template');
    for (const [part, take] of found.parts) setPart(rules, null, part, take);
    if (!dropExceptions) return;
    for (const [system, own] of rules.systems) {
      FOUR.forEach((p) => own.delete(p));
      if (own.size === 0) rules.systems.delete(system);
    }
    for (const [game, own] of rules.games) {
      FOUR.forEach((p) => own.parts.delete(p));
      own.items.clear();
      if (own.parts.size === 0) rules.games.delete(game);
    }
  }

  save(rules: MockRules, text: string): void {
    const name = text.trim();
    if (!name || name.length > 80)
      throw new BackendError('bad-request', 'the name is empty or too long');
    const same = (t: Template) =>
      [t.id, t.name].some((n) => n.toLowerCase() === name.toLowerCase());
    if (
      SPANISH.includes(name.normalize().toLowerCase()) ||
      [...COVERLY, ...this.saved].some(same)
    )
      throw new BackendError('device-template-exists');
    this.saved.push({
      id: `t${this.next++}`,
      name,
      built_in: false,
      parts: FOUR.map((p) => [p, resolve(rules, null, p).take]),
    });
    this.saved.sort((a, b) => a.name.localeCompare(b.name));
  }

  delete(id: string): void {
    this.saved = this.saved.filter((t) => t.id !== id);
  }
}
