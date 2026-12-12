import i18n, { type BackendModule, type ResourceKey } from "i18next";
import { initReactI18next } from "react-i18next";
import LanguageDetector from "i18next-browser-languagedetector";

// English is the fallback language, so it stays in the main bundle.
// Every other locale is a separate chunk that is only downloaded when that
// language is actually used (the locale files add up to ~2 MB of JSON).
import en from "./locales/en.json";

type LocaleLoader = () => Promise<{ default: ResourceKey }>;

const LOCALE_LOADERS: Record<string, LocaleLoader> = {
    zh: () => import("./locales/zh.json"),
    "zh-TW": () => import("./locales/zh-TW.json"),
    ja: () => import("./locales/ja.json"),
    tr: () => import("./locales/tr.json"),
    vi: () => import("./locales/vi.json"),
    pt: () => import("./locales/pt.json"),
    ru: () => import("./locales/ru.json"),
    ko: () => import("./locales/ko.json"),
    ar: () => import("./locales/ar.json"),
    es: () => import("./locales/es.json"),
    my: () => import("./locales/my.json"),
};

// Regional codes that share a locale file.
const LOCALE_ALIASES: Record<string, string> = {
    "zh-CN": "zh",
    "vi-VN": "vi",
    "pt-BR": "pt",
    "es-ES": "es",
    "es-MX": "es",
    ms: "my",
    "ms-MY": "my",
};

export const resolveLocaleFile = (language: string): string =>
    LOCALE_ALIASES[language] ?? language;

const lazyLocaleBackend: BackendModule = {
    type: "backend",
    init() {},
    read(language, _namespace, callback) {
        const code = resolveLocaleFile(language);
        if (code === "en") {
            callback(null, en);
            return;
        }
        const load = LOCALE_LOADERS[code];
        if (!load) {
            // Unknown code (e.g. "pt" generic lookups for unsupported regions): fall back to English.
            callback(null, {});
            return;
        }
        load()
            .then((module) => callback(null, module.default))
            .catch((error) => callback(error, false));
    },
};

/**
 * Resolves once the detected language (and the English fallback) are loaded.
 * main.tsx waits for it before the first render, so users never see a flash
 * of English before their own language arrives.
 */
export const i18nReady = i18n
    .use(lazyLocaleBackend)
    // detect user language
    // learn more: https://github.com/i18next/i18next-browser-languagedetector
    .use(LanguageDetector)
    // pass the i18n instance to react-i18next.
    .use(initReactI18next)
    // init i18next
    // for all options read: https://www.i18next.com/overview/configuration-options
    .init({
        resources: {
            en: {
                translation: en,
            },
        },
        // Keep the bundled English resources and load the rest through the backend.
        partialBundledLanguages: true,
        fallbackLng: "en",
        debug: false, // Set to true for development

        interpolation: {
            escapeValue: false, // not needed for react as it escapes by default
        },
        react: {
            // Language switches load a chunk first; keep showing the current
            // language meanwhile instead of suspending the whole tree.
            useSuspense: false,
        },
    })
    .catch((error) => {
        console.error("Failed to initialise i18n:", error);
    });

export default i18n;
