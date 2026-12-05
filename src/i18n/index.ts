import { useCallback } from "react";

import { useSettingsStore } from "@/store/settings";

import { en, type MessageKey, type Messages } from "./en";
import { ru } from "./ru";
import { uz } from "./uz";

export type { MessageKey };

const dictionaries: Record<string, Messages> = { en, ru, uz };

export const LANGUAGES: { code: string; label: string }[] = [
  { code: "en", label: "English" },
  { code: "ru", label: "Русский" },
  { code: "uz", label: "O'zbekcha" },
];

/** Resolves a language setting ("system" or a code) to a supported code. */
export function resolveLanguage(setting: string | undefined): string {
  const code = !setting || setting === "system" ? navigator.language : setting;
  const base = code.toLowerCase().split(/[-_]/)[0];
  return base in dictionaries ? base : "en";
}

export function translate(language: string, key: MessageKey, values?: Record<string, string | number>): string {
  const template = (dictionaries[language] ?? en)[key] ?? en[key];
  if (!values) return template;
  return template.replace(/\{(\w+)\}/g, (match, name: string) =>
    name in values ? String(values[name]) : match,
  );
}

/** Translation function bound to the current language setting. */
export function useT() {
  const setting = useSettingsStore((s) => s.settings?.appearance.language);
  const language = resolveLanguage(setting);
  return useCallback(
    (key: MessageKey, values?: Record<string, string | number>) => translate(language, key, values),
    [language],
  );
}

export function useLanguage(): string {
  return resolveLanguage(useSettingsStore((s) => s.settings?.appearance.language));
}

/** Translation outside React components (actions, toasts). */
export function tr(key: MessageKey, values?: Record<string, string | number>): string {
  return translate(resolveLanguage(useSettingsStore.getState().settings?.appearance.language), key, values);
}
