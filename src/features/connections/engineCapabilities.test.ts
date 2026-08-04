import { describe, expect, it } from 'vitest';
import { ENGINE_DEFINITIONS, supportsEngineCapability } from './engineCapabilities';

describe('engine capability registry', () => {
    it('defines a safe unique port and label for every engine', () => {
        expect(Object.values(ENGINE_DEFINITIONS).map((engine) => engine.id)).toEqual([
            'mysql',
            'postgres',
            'sqlite',
            'mssql',
            'oracle',
        ]);
        expect(ENGINE_DEFINITIONS.mssql.defaultPort).toBe(1433);
        expect(ENGINE_DEFINITIONS.oracle.defaultPort).toBe(1521);
    });

    it('fails closed for unsupported write workflows on new engines', () => {
        expect(supportsEngineCapability('mssql', 'query')).toBe(true);
        expect(supportsEngineCapability('mssql', 'gridWrite')).toBe(false);
        expect(supportsEngineCapability('oracle', 'schemaWrite')).toBe(false);
        expect(ENGINE_DEFINITIONS.oracle.runtimeRequirement).toContain('Instant Client');
    });
});
