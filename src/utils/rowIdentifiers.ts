import { type ColumnSchema, type RowIdentifier } from '../types';

/**
 * Prefer primary-key columns for mutations. When a table has no primary key,
 * use every schema column so the backend can still build a parameterized match.
 */
export const getRowIdentifier = (row: string[], resultColumns: string[], schema: ColumnSchema[]): RowIdentifier => {
    const primaryKeys = schema.filter((column) => column.is_primary_key);
    const identifierColumns = primaryKeys.length > 0 ? primaryKeys : schema;
    const columns: string[] = [];
    const values: (string | null)[] = [];

    identifierColumns.forEach((column) => {
        const index = resultColumns.indexOf(column.name);
        if (index === -1) return;
        columns.push(column.name);
        const value = row[index];
        values.push(value === null || value === 'NULL' ? null : String(value));
    });

    return { columns, values };
};
