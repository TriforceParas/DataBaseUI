import * as api from '../api';

/**
 * Get the connection string for a connection by ID.
 * Returns an opaque backend session ID. Credentials never enter JavaScript.
 */
export async function getConnectionString(connectionId: number, databaseName?: string): Promise<string> {
    return await api.getConnectionString(connectionId, databaseName);
}
