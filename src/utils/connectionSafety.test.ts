import { afterEach, describe, expect, it, vi } from 'vitest';
import { type Connection } from '../types';
import * as dialogs from '../components/common/dialogService';
import { confirmWritableProduction } from './connectionSafety';

const connection = (overrides: Partial<Connection> = {}): Connection => ({
    id: 1,
    name: 'Production',
    db_type: 'postgres',
    host: 'database.internal',
    port: 5432,
    environment: 'production',
    read_only: false,
    ssh_auth_method: 'key',
    connect_timeout_seconds: 15,
    query_timeout_seconds: 120,
    query_row_limit: 10_000,
    query_result_limit_bytes: 10 * 1024 * 1024,
    idle_timeout_seconds: 600,
    ssh_timeout_seconds: 10,
    ...overrides,
});

describe('production write confirmation', () => {
    afterEach(() => {
        vi.restoreAllMocks();
    });

    it('does not ask for non-production or read-only connections', async () => {
        const ask = vi.spyOn(dialogs, 'typedConfirmDialog');

        expect(await confirmWritableProduction(connection({ environment: 'development' }))).toBe(true);
        expect(await confirmWritableProduction(connection({ read_only: true }))).toBe(true);
        expect(ask).not.toHaveBeenCalled();
    });

    it('requires typing the exact connection name for writable production', async () => {
        const ask = vi.spyOn(dialogs, 'typedConfirmDialog');
        ask.mockResolvedValueOnce(false).mockResolvedValueOnce(true);

        expect(await confirmWritableProduction(connection())).toBe(false);
        expect(await confirmWritableProduction(connection())).toBe(true);
        expect(ask).toHaveBeenCalledWith(expect.objectContaining({ expected: 'Production', danger: true }));
    });
});
