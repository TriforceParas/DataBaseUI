import { useEffect } from 'react';
import styles from '../../styles/ScreenshotProgress.module.css';

export const ScreenshotProgress = () => {
    useEffect(() => {
        document.documentElement.classList.add('screenshot-progress-window');

        return () => {
            document.documentElement.classList.remove('screenshot-progress-window');
        };
    }, []);

    return (
        <main className={styles.window} role="status" aria-live="polite" aria-label="Creating schema screenshot">
            <div className={styles.glow} aria-hidden="true" />

            <section className={styles.panel}>
                <div className={styles.visual} aria-hidden="true">
                    <span className={styles.orbit} />
                    <svg className={styles.diagramIcon} viewBox="0 0 48 48" fill="none">
                        <path d="M15 15.5H33M15 32.5H33M15 15.5V32.5M33 15.5V32.5" />
                        <rect x="8.5" y="9" width="13" height="13" rx="3" />
                        <rect x="26.5" y="26" width="13" height="13" rx="3" />
                    </svg>
                </div>

                <div className={styles.copy}>
                    <h1>Creating your diagram</h1>
                    <p>Rendering tables and relationships at high resolution.</p>
                </div>

                <div className={styles.progress} aria-hidden="true">
                    <span />
                </div>

                <div className={styles.statusLine}>
                    <span className={styles.statusDot} aria-hidden="true" />
                    Preparing a crisp PNG export
                </div>
            </section>
        </main>
    );
};
