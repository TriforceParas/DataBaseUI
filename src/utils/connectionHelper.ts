import { invoke } from '@tauri-apps/api/core';
import { Connection } from '../types';

/**
 * Get the connection string for a connection by ID.
 * Returns an opaque backend session ID. Credentials never enter JavaScript.
 */
export async function getConnectionString(connectionId: number, databaseName?: string): Promise<string> {
    return await invoke<string>('get_connection_string', {
        connectionId,
        databaseName
    });
}

/**
 * Build a display-friendly connection string from connection metadata.
 * This does NOT include credentials (safe for display).
 */
export function buildDisplayConnectionString(conn: Connection): string {
    if (conn.db_type === 'sqlite') {
        return `sqlite://${conn.host}`;
    }

    let url = `${conn.db_type}://`;
    url += `${conn.host}:${conn.port}`;

    if (conn.database_name) {
        url += `/${conn.database_name}`;
    }

    if (conn.ssl_mode) {
        url += `?sslmode=${conn.ssl_mode}`;
    }

    return url;
}
