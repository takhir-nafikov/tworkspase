import { describe, expect, it } from 'vitest';
import source from './App.svelte?raw';
import ru from './locales/ru.json';

describe('localization usage', () => {
  it('uses only keys that exist in the Russian locale', () => {
    const keys = [...source.matchAll(/\bt\('([^']+)'\)/g)].map((match) => match[1]);
    const missing = [...new Set(keys)].filter((key) => !(key in ru));
    expect(missing).toEqual([]);
  });
});