import { WebviewWindow } from '@tauri-apps/api/webviewWindow';
import { check } from '@tauri-apps/plugin-updater';

export type AvailableUpdate = {
    currentVersion: string;
    version: string;
};

let activeCheck: Promise<AvailableUpdate | null> | null = null;

/**
 * Checks signed GitHub Releases metadata and opens the isolated update window.
 * Concurrent callers share one request so React StrictMode cannot duplicate it.
 */
export const checkForUpdates = async (): Promise<AvailableUpdate | null> => {
    if (activeCheck) return activeCheck;

    activeCheck = (async () => {
        try {
            const update = await check({ timeout: 10_000 });
            if (!update) return null;

            try {
                const available = {
                    currentVersion: update.currentVersion,
                    version: update.version,
                };
                const label = 'update-notification';
                const existing = await WebviewWindow.getByLabel(label);
                if (existing) {
                    await existing.show();
                    await existing.setFocus();
                    return available;
                }

                const updateWindow = new WebviewWindow(label, {
                    url: `index.html?window=update-notification&current=${encodeURIComponent(update.currentVersion)}&new=${encodeURIComponent(update.version)}`,
                    title: 'Signed Update Available',
                    width: 800,
                    height: 220,
                    minWidth: 640,
                    minHeight: 220,
                    resizable: false,
                    alwaysOnTop: true,
                    skipTaskbar: true,
                    center: true,
                });
                updateWindow.once('tauri://error', (error) => {
                    console.error('Unable to open the update window', error);
                });
                return available;
            } finally {
                await update.close().catch(() => undefined);
            }
        } catch (error) {
            // Startup must remain usable when offline or when GitHub is unavailable.
            console.warn('Signed update check was unavailable', error);
            return null;
        } finally {
            activeCheck = null;
        }
    })();

    return activeCheck;
};
