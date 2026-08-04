import { invokeCommand } from './client';

export interface StructuredEventInput {
    correlation_id: string;
    level: 'info' | 'warn' | 'error';
    event:
        'data.read' | 'query.execute' | 'data.change' | 'schema.change' | 'connection.operation' | 'application.error';
    component: 'workspace' | 'query_editor' | 'data_grid' | 'schema_editor' | 'connection' | 'frontend';
    outcome: 'success' | 'error' | 'cancelled';
    duration_ms?: number | null;
    rows_affected?: number | null;
    error_code?: 'none' | 'cancelled' | 'timeout' | 'constraint' | 'authorization' | 'connection' | 'unknown' | null;
}

export interface AppEventResponse extends StructuredEventInput {
    id: string;
    timestamp: string;
}

export const recordAppEvent = (event: StructuredEventInput) =>
    invokeCommand<AppEventResponse>('record_app_event', { event });

export const listAppEvents = (limit = 500) => invokeCommand<AppEventResponse[]>('list_app_events', { limit });

export const clearAppEvents = () => invokeCommand<void>('clear_app_events');
