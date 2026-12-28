import type { Locale } from './i18n/landing';

/** Prefix a root-relative path with the configured site base. */
export const url = (path: string): string => `${import.meta.env.BASE_URL.replace(/\/$/, '')}${path}`;

/** Point a docs path at the given locale; English is the root locale and has no prefix. */
export const localized = (locale: Locale, path: string): string =>
	locale === 'en' ? url(path) : url(`/zh-cn${path}`);
