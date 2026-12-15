export type Language = "fr" | "en";

export const languages: Language[] = ["fr", "en"];

let activeLanguage: Language = "fr";

export function setActiveLanguage(language: Language): void {
  activeLanguage = language;
}

export function currentLanguage(): Language {
  return activeLanguage;
}

export function localeFor(language: Language): string {
  return language === "en" ? "en-US" : "fr-FR";
}

export function activeLocale(): string {
  return localeFor(activeLanguage);
}
