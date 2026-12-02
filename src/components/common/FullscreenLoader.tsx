import React from 'react';
import styles from '../../styles/FullscreenLoader.module.css';
import { LoadingBadge } from './LoadingBadge';

interface FullscreenLoaderProps {
    isVisible: boolean;
    message?: string;
    /** Optional secondary line, e.g. what is happening or why it may take a while. */
    detail?: string;
}

const databaseIcon = (
    <svg viewBox="0 0 24 24" fill="none">
        <ellipse cx="12" cy="5.5" rx="7" ry="2.5" />
        <path d="M5 5.5v13c0 1.38 3.13 2.5 7 2.5s7-1.12 7-2.5v-13" />
        <path className={styles.band} d="M5 9.83c0 1.38 3.13 2.5 7 2.5s7-1.12 7-2.5" />
        <path
            className={styles.band}
            style={{ animationDelay: '0.2s' }}
            d="M5 14.17c0 1.38 3.13 2.5 7 2.5s7-1.12 7-2.5"
        />
        <path
            className={styles.band}
            style={{ animationDelay: '0.4s' }}
            d="M5 18.5c0 1.38 3.13 2.5 7 2.5s7-1.12 7-2.5"
        />
    </svg>
);

export const FullscreenLoader: React.FC<FullscreenLoaderProps> = ({ isVisible, message = 'Processing...', detail }) => {
    if (!isVisible) return null;

    return (
        <div className={styles.backdrop} role="status" aria-live="polite" aria-busy="true">
            <div className={styles.card}>
                <LoadingBadge icon={databaseIcon} />

                <div className={styles.copy}>
                    <p className={styles.message}>{message}</p>
                    {detail && <p className={styles.detail}>{detail}</p>}
                </div>
            </div>
        </div>
    );
};
