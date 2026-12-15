import { createContext, useContext, useEffect, useMemo, type ReactNode } from "react";
import { localeFor, setActiveLanguage, type Language } from "./locale";
import type { Translator } from "./messages";
import { translate } from "./translate";

export { languages, localeFor, type Language } from "./locale";
export { translate, t } from "./translate";
export type { MessageKey, MessageParams, Translator } from "./messages";

type I18nValue = { language: Language; locale: string; t: Translator };

const defaultValue: I18nValue = {
  language: "fr",
  locale: "fr-FR",
  t: (key, params) => translate("fr", key, params),
};

const I18nContext = createContext<I18nValue>(defaultValue);

export function I18nProvider({ language, children }: { language: Language; children: ReactNode }) {
  setActiveLanguage(language);
  useEffect(() => {
    document.documentElement.lang = language;
  }, [language]);
  const value = useMemo<I18nValue>(() => ({
    language,
    locale: localeFor(language),
    t: (key, params) => translate(language, key, params),
  }), [language]);
  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}

export function useI18n(): I18nValue {
  return useContext(I18nContext);
}
