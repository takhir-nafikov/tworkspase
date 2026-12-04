import { describe, expect, it } from 'vitest';
import en from './locales/en.json';
import ru from './locales/ru.json';

function placeholders(value: string): string[] {
  return [...value.matchAll(/\{([a-zA-Z0-9_]+)\}/g)]
    .map((match) => match[1])
    .sort();
}

describe('localization resources', () => {
  it('have the same keys in Russian and English', () => {
    expect(Object.keys(en).sort()).toEqual(Object.keys(ru).sort());
  });

  it('keep the same placeholders in both languages', () => {
    const mismatches = Object.keys(ru).filter((key) => {
      const left = placeholders(ru[key as keyof typeof ru]);
      const right = placeholders(en[key as keyof typeof en]);
      return JSON.stringify(left) !== JSON.stringify(right);
    });
    expect(mismatches).toEqual([]);
  });

  it('have no empty strings', () => {
    expect(Object.entries(ru).filter(([, value]) => !value.trim())).toEqual([]);
    expect(Object.entries(en).filter(([, value]) => !value.trim())).toEqual([]);
  });
});