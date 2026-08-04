import { afterEach, describe, expect, it, vi } from 'vitest';
import { type Connection } from '../types';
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

    it('does not prompt for non-production or read-only connections', () => {
        const prompt = vi.spyOn(window, 'prompt');

        expect(confirmWritableProduction(connection({ environment: 'development' }))).toBe(true);
        expect(confirmWritableProduction(connection({ read_only: true }))).toBe(true);
        expect(prompt).not.toHaveBeenCalled();
    });

    it('requires the exact connection name for writable production', () => {
        const prompt = vi.spyOn(window, 'prompt');
        prompt.mockReturnValueOnce('wrong').mockReturnValueOnce('Production');

        expect(confirmWritableProduction(connection())).toBe(false);
        expect(confirmWritableProduction(connection())).toBe(true);
    });
});
