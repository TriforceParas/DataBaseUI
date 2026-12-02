import React from 'react';
import { RiZoomInLine, RiZoomOutLine } from 'react-icons/ri';
import styles from '../../styles/DisplaySettings.module.css';
import { AppPreview } from './AppPreview';

// Matches the Ctrl +/- limits in useAppSystem so the slider never disagrees with the shortcuts.
const MIN_ZOOM = 0.5;
const MAX_ZOOM = 2;
const STEP = 0.1;
const PRESETS = [0.8, 0.9, 1, 1.1, 1.25, 1.5];

const clamp = (value: number) => Math.round(Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, value)) * 100) / 100;
const percent = (value: number) => `${Math.round(value * 100)}%`;

interface DisplaySettingsProps {
    zoom: number;
    setZoom: (zoom: number) => void;
}

export const DisplaySettings: React.FC<DisplaySettingsProps> = ({ zoom, setZoom }) => (
    <section className={styles.display}>
        <header>
            <h3 className={styles.title}>Interface scale</h3>
            <p className={styles.subtitle}>
                Make text and controls larger or smaller. The preview shows how much of the workspace fits at each size.
            </p>
        </header>

        <div className={styles.controls}>
            <div className={styles.sliderRow}>
                <button
                    type="button"
                    className={styles.iconButton}
                    onClick={() => setZoom(clamp(zoom - STEP))}
                    disabled={zoom <= MIN_ZOOM}
                    aria-label="Decrease scale"
                >
                    <RiZoomOutLine size={16} />
                </button>
                <input
                    type="range"
                    className={styles.slider}
                    min={MIN_ZOOM}
                    max={MAX_ZOOM}
                    step={0.05}
                    value={zoom}
                    onChange={(e) => setZoom(clamp(parseFloat(e.target.value)))}
                    aria-label="Interface scale"
                    aria-valuetext={percent(zoom)}
                />
                <button
                    type="button"
                    className={styles.iconButton}
                    onClick={() => setZoom(clamp(zoom + STEP))}
                    disabled={zoom >= MAX_ZOOM}
                    aria-label="Increase scale"
                >
                    <RiZoomInLine size={16} />
                </button>
                <span className={styles.value}>{percent(zoom)}</span>
            </div>

            <div className={styles.presets} role="group" aria-label="Scale presets">
                {PRESETS.map((preset) => (
                    <button
                        key={preset}
                        type="button"
                        className={
                            Math.abs(zoom - preset) < 0.001 ? `${styles.preset} ${styles.presetActive}` : styles.preset
                        }
                        onClick={() => setZoom(preset)}
                    >
                        {preset === 1 ? '100% · Default' : percent(preset)}
                    </button>
                ))}
            </div>

            <p className={styles.hint}>
                Shortcuts: <kbd>Ctrl</kbd> <kbd>+</kbd> / <kbd>Ctrl</kbd> <kbd>−</kbd> to adjust, <kbd>Ctrl</kbd>{' '}
                <kbd>0</kbd> to reset.
            </p>
        </div>

        <AppPreview zoom={zoom} />
    </section>
);
