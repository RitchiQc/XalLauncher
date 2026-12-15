import { en } from "./en";
import { fr } from "./fr";
import { currentLanguage, type Language } from "./locale";
import type { MessageKey, MessageParams } from "./messages";

const dictionaries: Record<Language, Record<MessageKey, string>> = { fr, en };

function interpolate(template: string, params?: MessageParams): string {
  if (!params) return template;
  return template.replace(/\{(\w+)\}/g, (match, key: string) => {
    const value = params[key];
    return value === undefined ? match : String(value);
  });
}

export function translate(language: Language, key: MessageKey, params?: MessageParams): string {
  const template = dictionaries[language]?.[key] ?? fr[key] ?? key;
  return interpolate(template, params);
}

/** Traduction hors composant (formatage, contexte, tests) dans la langue active. */
export function t(key: MessageKey, params?: MessageParams): string {
  return translate(currentLanguage(), key, params);
}
