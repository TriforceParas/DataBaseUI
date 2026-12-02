import { useEffect } from 'react';
import styles from '../../styles/ScreenshotProgress.module.css';
import { LoadingBadge } from './LoadingBadge';

const diagramIcon = (
    <svg viewBox="0 0 24 24" fill="none">
        <rect x="3" y="3" width="8" height="7" rx="1.5" />
        <rect x="13" y="14" width="8" height="7" rx="1.5" />
        <path className={styles.link} d="M7 10v7.5h6" />
    </svg>
);

export const ScreenshotProgress = () => {
    useEffect(() => {
        document.documentElement.classList.add('screenshot-progress-window');

        return () => {
            document.documentElement.classList.remove('screenshot-progress-window');
        };
    }, []);

    return (
        <main className={styles.window} role="status" aria-live="polite" aria-busy="true">
            <LoadingBadge icon={diagramIcon} />

            <div className={styles.copy}>
                <h1>Creating your diagram</h1>
                <p>Rendering tables and relationships to PNG.</p>
            </div>
        </main>
    );
};
