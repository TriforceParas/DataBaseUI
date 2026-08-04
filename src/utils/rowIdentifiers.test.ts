import { describe, expect, it } from 'vitest';
import { type ColumnSchema } from '../types';
import { getRowIdentifier } from './rowIdentifiers';

const column = (name: string, isPrimaryKey = false): ColumnSchema => ({
    name,
    type_name: 'TEXT',
    is_nullable: false,
    is_primary_key: isPrimaryKey,
    is_auto_increment: false,
    is_unique: isPrimaryKey,
    default_value: null,
});

describe('row identifiers', () => {
    it('uses primary keys when they exist', () => {
        const identifier = getRowIdentifier(['42', 'Ada'], ['id', 'name'], [column('id', true), column('name')]);

        expect(identifier).toEqual({ columns: ['id'], values: ['42'] });
    });

    it('falls back to all columns and preserves nulls', () => {
        const identifier = getRowIdentifier(
            ['Ada', 'NULL'],
            ['name', 'nickname'],
            [column('name'), column('nickname')]
        );

        expect(identifier).toEqual({
            columns: ['name', 'nickname'],
            values: ['Ada', null],
        });
    });
});
