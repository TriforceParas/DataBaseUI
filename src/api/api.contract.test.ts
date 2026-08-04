import { beforeEach, describe, expect, it, vi } from 'vitest';

const { invokeMock } = vi.hoisted(() => ({
    invokeMock: vi.fn().mockResolvedValue(undefined),
}));

vi.mock('@tauri-apps/api/core', () => ({
    invoke: invokeMock,
}));

import * as api from './index';
import { type ConnectionConfigInput } from './connections';
import { emptyFilterGroup } from '../features/filters/filterModel';

const connectionConfig: ConnectionConfigInput = {
    dbType: 'postgres',
    host: 'database.internal',
    port: 5432,
    databaseName: 'app',
    credentialId: 'credential-id',
    sslMode: 'verify-full',
    tlsCertificateId: 'tls-id',
    sshEnabled: false,
    sshHost: null,
    sshPort: null,
    sshUsername: null,
    sshKeyId: null,
    sshHostKeyPolicy: null,
    sshAuthMethod: 'key',
    environment: 'production',
    readOnly: true,
    connectTimeoutSeconds: 15,
    queryTimeoutSeconds: 120,
    queryRowLimit: 10_000,
    queryResultLimitBytes: 10 * 1024 * 1024,
    idleTimeoutSeconds: 600,
    sshTimeoutSeconds: 10,
    cloudProvider: 'aws-rds',
};

describe('typed Tauri command contracts', () => {
    beforeEach(() => {
        invokeMock.mockClear();
    });

    it.each([
        ['list connections', () => api.listConnections(), 'list_connections', undefined],
        [
            'save connection profile',
            () => api.saveConnectionProfile('Production', connectionConfig),
            'save_connection',
            { name: 'Production', ...connectionConfig },
        ],
        [
            'update connection profile',
            () => api.updateConnectionProfile(42, 'Production', connectionConfig),
            'update_connection',
            { id: 42, name: 'Production', ...connectionConfig },
        ],
        [
            'verify saved connection',
            () => api.verifyConnectionById(42),
            'verify_connection_by_id',
            { connectionId: 42 },
        ],
        [
            'run connection diagnostics',
            () => api.diagnoseConnectionConfig('diagnostic-id', connectionConfig),
            'diagnose_connection_config',
            { diagnosticId: 'diagnostic-id', ...connectionConfig },
        ],
        [
            'resolve opaque session',
            () => api.getConnectionString(42, 'app'),
            'get_connection_string',
            { connectionId: 42, databaseName: 'app' },
        ],
        [
            'check session health',
            () => api.checkSessionHealth('session:1'),
            'check_session_health',
            { sessionId: 'session:1' },
        ],
        ['list credentials', () => api.listCredentials(), 'list_credentials', undefined],
        [
            'save TLS profile',
            () => api.saveTlsCertificate('TLS', 'ca', 'certificate', 'key'),
            'save_tls_certificate',
            { name: 'TLS', caCertificate: 'ca', clientCertificate: 'certificate', clientKey: 'key' },
        ],
        ['get tables', () => api.getTables('session:1'), 'get_tables', { connectionString: 'session:1' }],
        [
            'execute query',
            () => api.executeQuery('session:1', 'select 1', 'confirmation'),
            'execute_query',
            { connectionString: 'session:1', query: 'select 1', budgetOverrideConfirmation: 'confirmation' },
        ],
        [
            'assign scoped tag',
            () => api.assignTag(42, 'app', 'users', 7),
            'assign_tag',
            { connectionId: 42, databaseName: 'app', tableName: 'users', tagId: 7 },
        ],
        [
            'load sidebar',
            () => api.getSidebarView({ connectionId: 42, connectionString: 'session:1', databaseName: 'app' }),
            'get_sidebar_view',
            { connectionId: 42, connectionString: 'session:1', databaseName: 'app' },
        ],
        [
            'create database',
            () => api.createDatabase('session:1', 'analytics'),
            'create_database',
            { connectionString: 'session:1', databaseName: 'analytics' },
        ],
        [
            'preview batch changes',
            () => api.previewBatchChanges('session:1', [], 'operation-id'),
            'preview_batch_changes',
            { connectionString: 'session:1', changes: [], operationId: 'operation-id' },
        ],
        [
            'open credential workspace',
            () => api.openConnectionWorkspace(42, { username: 'user', password: 'secret' }),
            'open_connection_window',
            { connectionId: 42, username: 'user', password: 'secret' },
        ],
        ['take window error', () => api.takeWindowError(), 'take_window_error', undefined],
    ])('%s', async (_name, call, command, payload) => {
        await call();
        expect(invokeMock).toHaveBeenCalledTimes(1);
        expect(invokeMock).toHaveBeenCalledWith(command, payload);
    });

    it('preserves the versioned nested filter payload', async () => {
        const filters = emptyFilterGroup();
        await api.saveTableFilters(42, 'app', 'users', filters);

        expect(invokeMock).toHaveBeenCalledWith('save_table_filters', {
            connectionId: 42,
            databaseName: 'app',
            tableName: 'users',
            filters,
        });
    });
});
