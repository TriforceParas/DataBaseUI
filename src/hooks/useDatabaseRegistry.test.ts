import { renderHook, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { type Connection } from '../types';

const apiMocks = vi.hoisted(() => ({
    getTables: vi.fn(),
    listConnections: vi.fn(),
    getTags: vi.fn(),
    getTableTags: vi.fn(),
}));

vi.mock('../api', () => apiMocks);

import { useDatabaseRegistry } from './useDatabaseRegistry';

const connection: Connection = {
    id: 42,
    name: 'Local MySQL',
    db_type: 'mysql',
    host: 'localhost',
    port: 3306,
    database_name: 'selected_database',
    credential_id: 'credential-id',
    ssh_auth_method: 'key',
    environment: 'development',
    read_only: false,
    connect_timeout_seconds: 15,
    query_timeout_seconds: 120,
    query_row_limit: 10_000,
    query_result_limit_bytes: 10 * 1024 * 1024,
    idle_timeout_seconds: 600,
    ssh_timeout_seconds: 10,
};

describe('useDatabaseRegistry', () => {
    beforeEach(() => {
        vi.clearAllMocks();
        apiMocks.getTables.mockResolvedValue(['accounts', 'users']);
        apiMocks.listConnections.mockResolvedValue([connection]);
        apiMocks.getTags.mockResolvedValue([]);
        apiMocks.getTableTags.mockResolvedValue([]);
    });

    it('waits for the selected database session before loading its tables', async () => {
        const { result, rerender } = renderHook(
            ({ sessionId }: { sessionId: string | null }) => useDatabaseRegistry(connection, sessionId),
            { initialProps: { sessionId: null as string | null } }
        );

        await waitFor(() => expect(apiMocks.listConnections).toHaveBeenCalledOnce());
        expect(apiMocks.getTables).not.toHaveBeenCalled();
        expect(result.current.tables).toEqual([]);

        rerender({ sessionId: 'session:selected-database' });

        await waitFor(() => expect(result.current.tables).toEqual(['accounts', 'users']));
        expect(apiMocks.getTables).toHaveBeenCalledOnce();
        expect(apiMocks.getTables).toHaveBeenCalledWith('session:selected-database');
        expect(result.current.refreshTrigger).toBe(1);
    });
});
