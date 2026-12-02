import { useEffect, useRef, useState } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { openUrl } from '@tauri-apps/plugin-opener';
import { relaunch } from '@tauri-apps/plugin-process';
import { check, type Update } from '@tauri-apps/plugin-updater';
import { RiArrowRightLine, RiDownloadCloud2Line, RiExternalLinkLine } from 'react-icons/ri';
import styles from '../../styles/UpdateWindow.module.css';
import { applyTheme, getSavedTheme } from '../../utils/themeUtils';
import { skipUpdateVersion } from '../../utils/updateManager';

const RELEASES_URL = 'https://github.com/TriforceParas/DataBaseUI/releases';

type Phase = 'loading' | 'ready' | 'downloading' | 'installing' | 'restarting' | 'error';

/** Release notes arrive as Markdown; show them as readable plain lines. */
const noteLines = (body: string | undefined) =>
    (body ?? '')
        .split('\n')
        .map((line) => line.trim())
        .filter(Boolean)
        .map((line) => ({
            heading: /^#+\s/.test(line),
            text: line
                .replace(/^#+\s*/, '')
                .replace(/^[-*]\s+/, '• ')
                .replace(/\*\*(.+?)\*\*/g, '$1')
                .replace(/\[(.+?)\]\((.+?)\)/g, '$1'),
        }));

const isLinux = typeof navigator !== 'undefined' && /Linux/i.test(navigator.userAgent);

export const UpdateNotificationWindow = () => {
    const params = new URLSearchParams(window.location.search);
    const [currentVersion, setCurrentVersion] = useState(params.get('current') ?? '');
    const [newVersion, setNewVersion] = useState(params.get('new') ?? '');
    const [notes, setNotes] = useState<ReturnType<typeof noteLines>>([]);
    const [phase, setPhase] = useState<Phase>('loading');
    const [progress, setProgress] = useState(0);
    const [error, setError] = useState('');
    const updateRef = useRef<Update | null>(null);

    useEffect(() => {
        applyTheme(getSavedTheme());
        void getCurrentWindow().setFocus();

        let cancelled = false;
        // Update objects belong to the webview that created them, so this window checks once and
        // keeps the result for both the release notes and the install.
        check({ timeout: 15_000 })
            .then((update) => {
                if (cancelled) return void update?.close();
                if (!update) {
                    setError('This update is no longer available.');
                    setPhase('error');
                    return;
                }
                updateRef.current = update;
                setCurrentVersion(update.currentVersion);
                setNewVersion(update.version);
                setNotes(noteLines(update.body));
                setPhase('ready');
            })
            .catch((cause) => {
                if (cancelled) return;
                setError(String(cause));
                setPhase('error');
            });

        return () => {
            cancelled = true;
            void updateRef.current?.close().catch(() => undefined);
        };
    }, []);

    const install = async () => {
        const update = updateRef.current;
        if (!update) return;
        setPhase('downloading');
        setProgress(0);
        let downloaded = 0;
        let total = 0;
        try {
            await update.downloadAndInstall(
                (event) => {
                    if (event.event === 'Started') total = event.data.contentLength ?? 0;
                    else if (event.event === 'Progress') {
                        downloaded += event.data.chunkLength;
                        if (total > 0) setProgress(Math.min(100, Math.round((downloaded / total) * 100)));
                    } else if (event.event === 'Finished') {
                        setProgress(100);
                        setPhase('installing');
                    }
                },
                { timeout: 15 * 60 * 1000 }
            );
            setPhase('restarting');
            await relaunch();
        } catch (cause) {
            setError(String(cause));
            setPhase('error');
        }
    };

    const close = () => void getCurrentWindow().close();
    const skip = () => {
        if (newVersion) skipUpdateVersion(newVersion);
        close();
    };
    const busy = phase === 'downloading' || phase === 'installing' || phase === 'restarting';

    return (
        <main className={styles.window}>
            <header className={styles.header}>
                <span className={styles.icon} aria-hidden="true">
                    <RiDownloadCloud2Line size={22} />
                </span>
                <div>
                    <h1>A new version of DB+ is available</h1>
                    <p className={styles.versions}>
                        <span>{currentVersion || 'current'}</span>
                        <RiArrowRightLine size={13} aria-hidden="true" />
                        <strong>{newVersion || 'new'}</strong>
                    </p>
                </div>
            </header>

            <section className={styles.notes} aria-label="What's new">
                {phase === 'loading' && <p className={styles.muted}>Loading release notes…</p>}
                {phase !== 'loading' && notes.length === 0 && (
                    <p className={styles.muted}>No release notes were published for this version.</p>
                )}
                {notes.map((line, index) =>
                    line.heading ? <h2 key={index}>{line.text}</h2> : <p key={index}>{line.text}</p>
                )}
            </section>

            {phase === 'error' && (
                <p className={styles.error} role="alert">
                    The update could not be installed: {error}
                </p>
            )}
            {isLinux && !busy && phase !== 'error' && (
                <p className={styles.hint}>
                    If you installed DB+ from a .deb or .rpm package, your system will ask for your password to install
                    the update.
                </p>
            )}

            <footer className={styles.footer}>
                {busy ? (
                    <div className={styles.progressBlock} role="status" aria-live="polite">
                        <span>
                            {phase === 'downloading'
                                ? `Downloading… ${progress}%`
                                : phase === 'installing'
                                  ? 'Verifying signature and installing…'
                                  : 'Restarting DB+…'}
                        </span>
                        <div className={styles.progressTrack}>
                            <div className={styles.progressBar} style={{ width: `${progress}%` }} />
                        </div>
                    </div>
                ) : (
                    <>
                        <button type="button" className={styles.link} onClick={() => void openUrl(RELEASES_URL)}>
                            All releases <RiExternalLinkLine size={13} />
                        </button>
                        <div className={styles.actions}>
                            <button type="button" className={styles.secondary} onClick={skip} disabled={!newVersion}>
                                Skip this version
                            </button>
                            <button type="button" className={styles.secondary} onClick={close}>
                                Later
                            </button>
                            <button
                                type="button"
                                className={styles.primary}
                                onClick={() => void install()}
                                disabled={phase !== 'ready'}
                            >
                                {phase === 'error' ? 'Unavailable' : 'Update and restart'}
                            </button>
                        </div>
                    </>
                )}
            </footer>
        </main>
    );
};
