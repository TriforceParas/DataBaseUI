import { WebviewWindow } from '@tauri-apps/api/webviewWindow';
import { check } from '@tauri-apps/plugin-updater';

export type AvailableUpdate = {
    currentVersion: string;
    version: string;
};

export type UpdateCheckResult =
    | { status: 'available'; update: AvailableUpdate }
    | { status: 'skipped'; update: AvailableUpdate }
    | { status: 'up-to-date' }
    | { status: 'error'; error: string };

interface CheckOptions {
    /** A user-initiated check: ignores "skip this version" and always opens the update window. */
    manual?: boolean;
}

const SKIPPED_VERSION_KEY = 'dbplus.update.skippedVersion';

export const getSkippedVersion = (): string | null => {
    try {
        return localStorage.getItem(SKIPPED_VERSION_KEY);
    } catch {
        return null;
    }
};

/** Remembers a version the user chose to skip; launch-time checks stay quiet for it. */
export const skipUpdateVersion = (version: string) => {
    try {
        localStorage.setItem(SKIPPED_VERSION_KEY, version);
    } catch {
        // Storage unavailable: the prompt simply shows again next launch.
    }
};

const openUpdateWindow = async (update: AvailableUpdate) => {
    const label = 'update-notification';
    const existing = await WebviewWindow.getByLabel(label);
    if (existing) {
        await existing.show();
        await existing.setFocus();
        return;
    }

    const updateWindow = new WebviewWindow(label, {
        url: `index.html?window=update-notification&current=${encodeURIComponent(update.currentVersion)}&new=${encodeURIComponent(update.version)}`,
        title: 'Update Available',
        width: 640,
        height: 480,
        minWidth: 520,
        minHeight: 360,
        resizable: true,
        center: true,
    });
    updateWindow.once('tauri://error', (error) => {
        console.error('Unable to open the update window', error);
    });
};

let activeCheck: Promise<UpdateCheckResult> | null = null;

/**
 * Checks signed GitHub Releases metadata and opens the isolated update window.
 * Concurrent callers share one request so React StrictMode cannot duplicate it.
 */
export const checkForUpdates = async ({ manual = false }: CheckOptions = {}): Promise<UpdateCheckResult> => {
    if (activeCheck) return activeCheck;

    activeCheck = (async (): Promise<UpdateCheckResult> => {
        try {
            const update = await check({ timeout: 10_000 });
            if (!update) return { status: 'up-to-date' };

            const available = { currentVersion: update.currentVersion, version: update.version };
            await update.close().catch(() => undefined);

            if (!manual && getSkippedVersion() === available.version) {
                return { status: 'skipped', update: available };
            }
            await openUpdateWindow(available);
            return { status: 'available', update: available };
        } catch (error) {
            // Startup must remain usable when offline or when GitHub is unavailable.
            console.warn('Signed update check was unavailable', error);
            return { status: 'error', error: String(error) };
        } finally {
            activeCheck = null;
        }
    })();

    return activeCheck;
};
