/**
 * Creates an opaque backend session and monitors it without replaying user
 * operations. SQLx reconnects dead pooled sockets; a failed SSH tunnel causes a
 * fresh session to be created with bounded backoff when vault credentials exist.
 */
import { useEffect, useRef, useState } from 'react';
import { type Connection, type SessionHealth } from '../types';
import * as api from '../api';

const RETRY_DELAYS_MS = [500, 1500, 4000];

export const useSession = (connection: Connection) => {
    const [sessionId, setSessionId] = useState<string | null>(null);
    const [isLoading, setIsLoading] = useState(false);
    const [isReconnecting, setIsReconnecting] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [health, setHealth] = useState<SessionHealth | null>(null);
    const sessionRef = useRef<string | null>(null);
    const reconnectingRef = useRef(false);

    useEffect(() => {
        let disposed = false;
        const oldSession = sessionRef.current;
        sessionRef.current = null;
        setSessionId(null);
        setHealth(null);
        setError(null);

        if (oldSession) void api.closeSession(oldSession).catch(() => undefined);
        if (!connection?.id)
            return () => {
                disposed = true;
            };

        const connect = async () => {
            setIsLoading(true);
            try {
                const created = await api.createSession(connection.id, connection.database_name || undefined);
                if (disposed) {
                    void api.closeSession(created).catch(() => undefined);
                    return;
                }
                sessionRef.current = created;
                setSessionId(created);
                setHealth({
                    healthy: true,
                    read_only: connection.read_only,
                    environment: connection.environment,
                    message: 'Connected',
                });
            } catch (reason) {
                if (!disposed) setError(String(reason));
            } finally {
                if (!disposed) setIsLoading(false);
            }
        };
        void connect();

        return () => {
            disposed = true;
            const active = sessionRef.current;
            sessionRef.current = null;
            if (active) void api.closeSession(active).catch(() => undefined);
        };
    }, [connection.id, connection.database_name, connection.environment, connection.read_only]);

    useEffect(() => {
        if (!sessionId) return;
        let disposed = false;

        const reconnect = async () => {
            if (reconnectingRef.current || (!connection.credential_id && connection.db_type !== 'sqlite')) return;
            reconnectingRef.current = true;
            setIsReconnecting(true);
            try {
                for (const delay of RETRY_DELAYS_MS) {
                    await new Promise((resolve) => window.setTimeout(resolve, delay));
                    if (disposed) return;
                    try {
                        const replacement = await api.createSession(
                            connection.id,
                            connection.database_name || undefined
                        );
                        if (disposed) {
                            void api.closeSession(replacement).catch(() => undefined);
                            return;
                        }
                        const previous = sessionRef.current;
                        sessionRef.current = replacement;
                        setSessionId(replacement);
                        setError(null);
                        if (previous) void api.closeSession(previous).catch(() => undefined);
                        return;
                    } catch (reason) {
                        setError(String(reason));
                    }
                }
            } finally {
                reconnectingRef.current = false;
                setIsReconnecting(false);
            }
        };

        const check = async () => {
            try {
                const result = await api.checkSessionHealth(sessionId);
                if (disposed) return;
                setHealth(result);
                if (!result.healthy) void reconnect();
            } catch (reason) {
                if (!disposed) {
                    setHealth({
                        healthy: false,
                        read_only: connection.read_only,
                        environment: connection.environment,
                        message: String(reason),
                    });
                    void reconnect();
                }
            }
        };

        void check();
        const timer = window.setInterval(() => void check(), 30_000);
        return () => {
            disposed = true;
            window.clearInterval(timer);
        };
    }, [
        sessionId,
        connection.id,
        connection.database_name,
        connection.credential_id,
        connection.db_type,
        connection.read_only,
        connection.environment,
    ]);

    return { sessionId, isLoading, isReconnecting, error, health };
};
