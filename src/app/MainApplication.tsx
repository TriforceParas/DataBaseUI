import { lazy, Suspense, useCallback, useEffect, useState } from 'react';
import * as api from '../api';
import { WelcomeScreen } from '../components/WelcomeScreen';
import { FullscreenLoader } from '../components/common/FullscreenLoader';
import { type Connection } from '../types';
import { confirmWritableProduction } from '../utils/connectionSafety';
import { openCredentialPromptWindow, openErrorWindow } from '../utils/windowManager';

const MainInterface = lazy(() =>
    import('../components/MainInterface').then((module) => ({ default: module.MainInterface }))
);

export const MainApplication = () => {
    const [activeConnection, setActiveConnection] = useState<Connection | null>(null);
    const [loading, setLoading] = useState(true);
    const connectionId = new URLSearchParams(window.location.search).get('connection_id');

    useEffect(() => {
        let active = true;
        const restoreConnection = async () => {
            if (connectionId) {
                try {
                    const connections = await api.listConnections();
                    const target = connections.find((connection) => connection.id === Number(connectionId));
                    if (active && target) setActiveConnection(target);
                } catch (error) {
                    console.error('Failed to restore connection', error);
                }
            }
            if (active) setLoading(false);
        };

        void restoreConnection();
        return () => {
            active = false;
        };
    }, [connectionId]);

    const openConnection = useCallback(async (connection: Connection) => {
        try {
            await api.openConnectionWorkspace(connection.id);
        } catch (error) {
            console.error('Failed to open connection window', error);
        }
    }, []);

    const switchConnection = useCallback(async (connection: Connection) => {
        if (!(await confirmWritableProduction(connection))) {
            await openErrorWindow(
                'Production Connection Cancelled',
                'The connection name must match exactly to enable production writes.'
            );
            return;
        }

        if (connection.db_type !== 'sqlite' && !connection.credential_id) {
            await openCredentialPromptWindow(connection.id, connection.name);
            return;
        }

        try {
            await api.verifyConnectionById(connection.id);
            setActiveConnection(connection);
        } catch (error) {
            const message = typeof error === 'string' ? error : `Failed to connect: ${JSON.stringify(error)}`;
            await openErrorWindow('Connection Failed', message);
        }
    }, []);

    if (loading) return <FullscreenLoader isVisible message="Restoring workspace..." />;

    return (
        <div style={{ width: '100vw', height: '100vh', display: 'flex', overflow: 'hidden' }}>
            {activeConnection ? (
                <Suspense fallback={<FullscreenLoader isVisible message="Loading workspace..." />}>
                    <MainInterface
                        key={activeConnection.id}
                        connection={activeConnection}
                        onSwitchConnection={switchConnection}
                    />
                </Suspense>
            ) : (
                <WelcomeScreen onConnect={openConnection} />
            )}
        </div>
    );
};
