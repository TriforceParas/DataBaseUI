/**
 * Theme Management Utilities
 *
 * Handles theme loading, application, and persistence.
 * Auto-loads all theme JSON files from the themes directory.
 */

import { type ThemeDefinition } from '../types';

type ThemeModule = { default?: ThemeDefinition } & Partial<ThemeDefinition>;

const themeFiles = import.meta.glob('../themes/*.json', { eager: true });

export const THEMES = Object.values(themeFiles).reduce<Record<string, ThemeDefinition>>(
    (acc, imported) => {
        const module = imported as ThemeModule;
        const theme = module.default ?? (module as ThemeDefinition);
        if (theme.id) {
            acc[theme.id] = theme;
        }
        return acc;
    },
    {} as Record<string, ThemeDefinition>
);

export const applyTheme = (themeId: string) => {
    const themeObj = THEMES[themeId];
    if (themeObj) {
        const root = document.documentElement;
        Object.entries(themeObj.colors).forEach(([key, value]) => {
            root.style.setProperty(`--${key}`, String(value));
        });
        root.dataset.theme = themeId;
        // Native controls (checkboxes, scrollbars, date pickers) follow the theme's brightness.
        root.style.colorScheme = themeObj.type === 'light' ? 'light' : 'dark';
        localStorage.setItem('app-theme', themeId);
    }
};

export const getSavedTheme = (): string => {
    const saved = localStorage.getItem('app-theme');
    return saved && THEMES[saved] ? saved : 'midnight-blue';
};
