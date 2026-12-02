import React, { useEffect, useMemo, useState } from 'react';
import { RiCheckLine, RiMoonLine, RiSunLine } from 'react-icons/ri';
import styles from '../../styles/ThemePicker.module.css';
import { THEMES } from '../../utils/themeUtils';

type ThemeMode = 'light' | 'dark';

interface ThemeSummary {
    id: string;
    name: string;
    type: string;
}

interface ThemePickerProps {
    theme: string;
    setTheme: (themeId: string) => void;
    availableThemes: ThemeSummary[];
}

interface BaseTheme {
    name: string;
    light?: string;
    dark?: string;
}

const baseName = (name: string) => name.replace(/ \((Light|Dark)\)/, '');

/** A miniature of the workspace (sidebar, toolbar, grid rows) painted with the theme's real tokens. */
const ThemeThumbnail: React.FC<{ themeId: string }> = ({ themeId }) => {
    const colors = THEMES[themeId]?.colors ?? {};
    const vars = {
        '--t-bg': colors['bg-primary'],
        '--t-panel': colors['bg-secondary'],
        '--t-raised': colors['bg-tertiary'],
        '--t-accent': colors['accent-primary'],
        '--t-text': colors['text-secondary'],
        '--t-muted': colors['text-muted'],
        '--t-border': colors['border-color'],
    } as React.CSSProperties;

    return (
        <div className={styles.thumb} style={vars} aria-hidden="true">
            <div className={styles.thumbSidebar}>
                <span className={styles.line} style={{ width: '70%' }} />
                <span className={`${styles.line} ${styles.lineActive}`} style={{ width: '55%' }} />
                <span className={styles.line} style={{ width: '62%' }} />
                <span className={styles.line} style={{ width: '45%' }} />
            </div>
            <div className={styles.thumbMain}>
                <span className={styles.accentBar} />
                <span className={`${styles.line} ${styles.lineStrong}`} style={{ width: '78%' }} />
                <span className={styles.line} style={{ width: '58%' }} />
                <div className={styles.thumbGrid}>
                    <span />
                    <span />
                    <span />
                </div>
            </div>
        </div>
    );
};

export const ThemePicker: React.FC<ThemePickerProps> = ({ theme, setTheme, availableThemes }) => {
    const currentTheme = availableThemes.find((t) => t.id === theme);
    const [mode, setMode] = useState<ThemeMode>(currentTheme?.type === 'dark' ? 'dark' : 'light');

    // Follow theme changes made elsewhere (e.g. a keyboard shortcut or another window).
    useEffect(() => {
        if (currentTheme?.type === 'light' || currentTheme?.type === 'dark') setMode(currentTheme.type);
    }, [currentTheme]);

    const baseThemes = useMemo(() => {
        const map = new Map<string, BaseTheme>();
        availableThemes.forEach((t) => {
            const name = baseName(t.name);
            const entry = map.get(name) ?? { name };
            if (t.type === 'light') entry.light = t.id;
            else entry.dark = t.id;
            map.set(name, entry);
        });
        return Array.from(map.values()).sort((a, b) => a.name.localeCompare(b.name));
    }, [availableThemes]);

    const currentBase = currentTheme ? baseName(currentTheme.name) : undefined;
    const visibleThemes = baseThemes.filter((base) => (mode === 'light' ? base.light : base.dark));

    const switchMode = (next: ThemeMode) => {
        if (next === mode) return;
        setMode(next);
        // Keep the same theme family when it has a variant for the new mode.
        const match = baseThemes.find((b) => b.name === currentBase);
        const targetId = next === 'light' ? match?.light : match?.dark;
        if (targetId) setTheme(targetId);
    };

    return (
        <section className={styles.picker}>
            <header className={styles.header}>
                <div>
                    <h3 className={styles.title}>Themes</h3>
                    <p className={styles.subtitle}>
                        Pick a theme. Themes with light and dark variants follow the mode switch.
                    </p>
                </div>

                <div className={styles.modeSwitch} role="radiogroup" aria-label="Appearance mode">
                    {(['light', 'dark'] as const).map((value) => (
                        <button
                            key={value}
                            type="button"
                            role="radio"
                            aria-checked={mode === value}
                            className={mode === value ? `${styles.modeOption} ${styles.modeActive}` : styles.modeOption}
                            onClick={() => switchMode(value)}
                        >
                            {value === 'light' ? <RiSunLine size={15} /> : <RiMoonLine size={15} />}
                            {value === 'light' ? 'Light' : 'Dark'}
                        </button>
                    ))}
                </div>
            </header>

            <h4 className={styles.sectionLabel}>
                {mode === 'light' ? 'Light themes' : 'Dark themes'}
                <span className={styles.count}>{visibleThemes.length}</span>
            </h4>

            <div className={styles.grid} role="radiogroup" aria-label="Theme">
                {visibleThemes.map((base) => {
                    const targetId = (mode === 'light' ? base.light : base.dark)!;
                    const isActive = base.name === currentBase;
                    return (
                        <button
                            key={base.name}
                            type="button"
                            role="radio"
                            aria-checked={isActive}
                            className={isActive ? `${styles.card} ${styles.cardActive}` : styles.card}
                            onClick={() => setTheme(targetId)}
                        >
                            <span className={styles.frame}>
                                <ThemeThumbnail themeId={targetId} />
                                {isActive && (
                                    <span className={styles.check} aria-hidden="true">
                                        <RiCheckLine size={13} />
                                    </span>
                                )}
                            </span>
                            <span className={styles.name}>{base.name}</span>
                        </button>
                    );
                })}
            </div>
        </section>
    );
};
