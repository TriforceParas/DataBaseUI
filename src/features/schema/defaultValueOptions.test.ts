import { describe, expect, it } from 'vitest';
import { getDefaultValueOptions, isGeneratedColumnType, supportsAutoIncrementDefault } from './defaultValueOptions';

const valuesFor = (input: Parameters<typeof getDefaultValueOptions>[0]) =>
    getDefaultValueOptions(input).map((option) => option.value);

describe('table creator default-value options', () => {
    it('offers numeric defaults and auto increment only for a compatible primary key', () => {
        expect(valuesFor({ dbType: 'mysql', columnType: 'INT', isNullable: false, isPrimaryKey: true })).toEqual([
            '',
            'AUTO_INCREMENT',
            '0',
            '1',
            '_CUSTOM_',
        ]);
        expect(valuesFor({ dbType: 'mysql', columnType: 'VARCHAR', isNullable: false, isPrimaryKey: true })).toEqual([
            '',
            '_CUSTOM_',
        ]);
    });

    it('uses defaults that match boolean, temporal, UUID, and JSON types', () => {
        expect(valuesFor({ dbType: 'postgres', columnType: 'BOOLEAN', isNullable: true, isPrimaryKey: false })).toEqual(
            ['', 'NULL', 'TRUE', 'FALSE', '_CUSTOM_']
        );
        expect(
            valuesFor({ dbType: 'postgres', columnType: 'TIMESTAMPTZ', isNullable: false, isPrimaryKey: false })
        ).toContain('CURRENT_TIMESTAMP');
        expect(valuesFor({ dbType: 'postgres', columnType: 'UUID', isNullable: false, isPrimaryKey: false })).toContain(
            'gen_random_uuid()'
        );
        expect(valuesFor({ dbType: 'mysql', columnType: 'JSON', isNullable: false, isPrimaryKey: false })).toEqual([
            '',
            '{}',
            '[]',
            '_CUSTOM_',
        ]);
    });

    it('applies engine-specific generated-column rules', () => {
        expect(supportsAutoIncrementDefault('sqlite', 'INTEGER')).toBe(true);
        expect(supportsAutoIncrementDefault('sqlite', 'BIGINT')).toBe(false);
        expect(isGeneratedColumnType('postgres', 'BIGSERIAL')).toBe(true);
        expect(isGeneratedColumnType('mysql', 'BIGSERIAL')).toBe(false);
    });
});
