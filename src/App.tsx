import { lazy, Suspense, useEffect, type ComponentType } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { DialogHost } from './components/common/Dialogs';
import { FullscreenLoader } from './components/common/FullscreenLoader';
import { ScreenshotProgress } from './components/common/ScreenshotProgress';
import { applyTheme, getSavedTheme } from './utils/themeUtils';
import { checkForUpdates } from './utils/updateManager';

const MainApplication = lazy(() =>
    import('./app/MainApplication').then((module) => ({ default: module.MainApplication }))
);
const ConnectionWindow = lazy(() =>
    import('./components/windows/ConnectionWindow').then((module) => ({ default: module.ConnectionWindow }))
);
const VaultWindow = lazy(() =>
    import('./components/windows/VaultWindow').then((module) => ({ default: module.VaultWindow }))
);
const ErrorWindow = lazy(() =>
    import('./components/windows/ErrorWindow').then((module) => ({ default: module.ErrorWindow }))
);
const CredentialPromptWindow = lazy(() =>
    import('./components/windows/CredentialPromptWindow').then((module) => ({ default: module.CredentialPromptWindow }))
);
const UpdateNotificationWindow = lazy(() =>
    import('./components/windows/UpdateNotificationWindow').then((module) => ({
        default: module.UpdateNotificationWindow,
    }))
);

const WINDOW_ROUTES: Record<string, ComponentType> = {
    connection: ConnectionWindow,
    vault: VaultWindow,
    error: ErrorWindow,
    'credential-prompt': CredentialPromptWindow,
    'update-notification': UpdateNotificationWindow,
};

function App() {
    useEffect(() => {
        applyTheme(getSavedTheme());
    }, []);

    useEffect(() => {
        if (getCurrentWindow().label === 'main') void checkForUpdates();
    }, []);

    const params = new URLSearchParams(window.location.search);
    const windowMode = params.get('window');
    const WindowRoute = windowMode ? WINDOW_ROUTES[windowMode] : undefined;

    if (params.get('mode') === 'loading') {
        return <ScreenshotProgress />;
    }

    return (
        <>
            <Suspense fallback={<FullscreenLoader isVisible message="Loading DB+..." />}>
                {WindowRoute ? <WindowRoute /> : <MainApplication />}
            </Suspense>
            <DialogHost />
        </>
    );
}

export default App;
