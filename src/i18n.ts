import en from './locales/en.json';
import ru from './locales/ru.json';

export type Locale = 'ru' | 'en';
export type MessageKey = keyof typeof ru;
export type Translate = (key: MessageKey) => string;

const messages: Record<Locale, Record<MessageKey, string>> = { ru, en };

export function translate(locale: Locale, key: MessageKey): string {
  return messages[locale][key];
}
