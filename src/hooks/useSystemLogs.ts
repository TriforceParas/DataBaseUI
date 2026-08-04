/**
 * Durable, redacted application event log.
 *
 * The legacy call signature is intentionally retained for callers, but SQL,
 * identifiers, row values, and raw error messages are classified and dropped
 * before the event crosses the Tauri boundary.
 */

import { useCallback, useEffect, useState } from 'react';
import { type AppEventResponse, type StructuredEventInput } from '../api/commands';
import { type LogEntry } from '../types/index';
import * as api from '../api';

const toLogEntry = (event: AppEventResponse): LogEntry => ({
    id: event.id,
    time: new Date(`${event.timestamp.replace(' ', 'T')}Z`).toLocaleString(),
    status: event.outcome === 'success' ? 'Success' : 'Error',
    level: event.level,
    event: event.event,
    component: event.component,
    outcome: event.outcome,
    correlationId: event.correlation_id,
    errorCode: event.error_code || undefined,
    durationMs: event.duration_ms ?? undefined,
    rows: event.rows_affected ?? undefined,
});

const classifyError = (raw?: string): StructuredEventInput['error_code'] => {
    const value = (raw || '').toLowerCase();
    if (!value) return 'none';
    if (value.includes('cancel')) return 'cancelled';
    if (value.includes('timeout') || value.includes('timed out')) return 'timeout';
    if (value.includes('constraint') || value.includes('foreign key') || value.includes('unique')) return 'constraint';
    if (value.includes('permission') || value.includes('denied') || value.includes('read-only')) return 'authorization';
    if (value.includes('connect') || value.includes('session') || value.includes('network')) return 'connection';
    return 'unknown';
};

const classifyOperation = (raw: string, hasTable: boolean): Pick<StructuredEventInput, 'event' | 'component'> => {
    const keyword = raw.trim().split(/\s+/, 1)[0]?.toUpperCase();
    if (['SELECT', 'SHOW', 'PRAGMA', 'EXPLAIN', 'DESCRIBE'].includes(keyword)) {
        return { event: 'data.read', component: hasTable ? 'data_grid' : 'query_editor' };
    }
    if (['CREATE', 'ALTER', 'DROP', 'TRUNCATE', 'RENAME'].includes(keyword)) {
        return { event: 'schema.change', component: 'schema_editor' };
    }
    if (['INSERT', 'UPDATE', 'DELETE', 'SET', 'BATCH'].includes(keyword)) {
        return { event: 'data.change', component: hasTable ? 'data_grid' : 'query_editor' };
    }
    return { event: 'query.execute', component: 'query_editor' };
};

export const useSystemLogs = () => {
    const [logs, setLogs] = useState<LogEntry[]>([]);

    const refreshLogs = useCallback(async () => {
        try {
            const events = await api.listAppEvents();
            setLogs(events.map(toLogEntry));
        } catch {
            // Logging must never disrupt database work.
        }
    }, []);

    useEffect(() => {
        void refreshLogs();
    }, [refreshLogs]);

    const addLog = useCallback(
        (
            rawOperation: string,
            status: 'Success' | 'Error',
            table?: string,
            rawError?: string,
            rows?: number,
            _actor: string = 'System'
        ) => {
            const classification = classifyOperation(rawOperation, Boolean(table));
            const event: StructuredEventInput = {
                correlation_id: crypto.randomUUID(),
                level: status === 'Success' ? 'info' : 'error',
                event: classification.event,
                component: classification.component,
                outcome:
                    status === 'Success' ? 'success' : classifyError(rawError) === 'cancelled' ? 'cancelled' : 'error',
                rows_affected: rows != null && rows >= 0 ? Math.trunc(rows) : null,
                error_code: classifyError(rawError),
            };
            void api
                .recordAppEvent(event)
                .then((stored) => setLogs((previous) => [toLogEntry(stored), ...previous].slice(0, 1_000)))
                .catch(() => undefined);
        },
        []
    );

    const clearLogs = useCallback(async () => {
        await api.clearAppEvents();
        setLogs([]);
    }, []);

    return { logs, addLog, clearLogs, refreshLogs };
};
