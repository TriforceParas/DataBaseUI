import { type DbType } from '../../types';

export const CUSTOM_DEFAULT_VALUE = '_CUSTOM_';

export interface DefaultValueOption {
    value: string;
    label: string;
}

interface DefaultValueOptionsInput {
    dbType: DbType;
    columnType: string;
    isNullable: boolean;
    isPrimaryKey: boolean;
}

const INTEGER_TYPES = new Set([
    'INT',
    'INTEGER',
    'BIGINT',
    'SMALLINT',
    'TINYINT',
    'SERIAL',
    'BIGSERIAL',
    'SMALLSERIAL',
]);
const NUMERIC_TYPES = new Set([
    ...INTEGER_TYPES,
    'DECIMAL',
    'NUMERIC',
    'REAL',
    'FLOAT',
    'DOUBLE',
    'DOUBLE PRECISION',
    'NUMBER',
    'BINARY_FLOAT',
    'BINARY_DOUBLE',
]);
const BOOLEAN_TYPES = new Set(['BOOLEAN', 'BOOL', 'BIT']);
const DATE_TYPES = new Set(['DATE']);
const TIME_TYPES = new Set(['TIME']);
const DATE_TIME_TYPES = new Set([
    'DATETIME',
    'DATETIME2',
    'DATETIMEOFFSET',
    'TIMESTAMP',
    'TIMESTAMPTZ',
    'TIMESTAMP WITH TIME ZONE',
]);
const UUID_TYPES = new Set(['UUID', 'UNIQUEIDENTIFIER']);
const JSON_TYPES = new Set(['JSON', 'JSONB']);

const normalizeColumnType = (columnType: string) =>
    columnType
        .trim()
        .toUpperCase()
        .replace(/\s*\([^)]*\)\s*$/, '');

export const isGeneratedColumnType = (dbType: DbType, columnType: string) =>
    dbType === 'postgres' && ['SERIAL', 'BIGSERIAL', 'SMALLSERIAL'].includes(normalizeColumnType(columnType));

export const supportsAutoIncrementDefault = (dbType: DbType, columnType: string) => {
    const type = normalizeColumnType(columnType);
    if (!INTEGER_TYPES.has(type)) return false;
    if (dbType === 'sqlite') return type === 'INTEGER';
    return dbType === 'mysql' || dbType === 'postgres';
};

export const getDefaultValueOptions = ({
    dbType,
    columnType,
    isNullable,
    isPrimaryKey,
}: DefaultValueOptionsInput): DefaultValueOption[] => {
    const type = normalizeColumnType(columnType);
    const generatedType = isGeneratedColumnType(dbType, type);
    if (generatedType) {
        return [{ value: 'AUTO_INCREMENT', label: 'Generated identity (SERIAL)' }];
    }
    const options: DefaultValueOption[] = [{ value: '', label: 'None' }];

    if (isNullable) options.push({ value: 'NULL', label: 'NULL' });

    if (isPrimaryKey && supportsAutoIncrementDefault(dbType, type)) {
        const label =
            dbType === 'postgres'
                ? 'Generated identity (SERIAL)'
                : dbType === 'sqlite'
                  ? 'AUTOINCREMENT'
                  : 'AUTO_INCREMENT';
        options.push({ value: 'AUTO_INCREMENT', label });
    }

    if (BOOLEAN_TYPES.has(type)) {
        if (dbType === 'mssql') {
            options.push({ value: '0', label: '0 (False)' }, { value: '1', label: '1 (True)' });
        } else {
            options.push({ value: 'TRUE', label: 'TRUE' }, { value: 'FALSE', label: 'FALSE' });
        }
    } else if (NUMERIC_TYPES.has(type)) {
        options.push({ value: '0', label: '0' }, { value: '1', label: '1' });
    }

    if (DATE_TYPES.has(type)) options.push({ value: 'CURRENT_DATE', label: 'CURRENT_DATE' });
    if (TIME_TYPES.has(type)) options.push({ value: 'CURRENT_TIME', label: 'CURRENT_TIME' });
    if (DATE_TIME_TYPES.has(type)) {
        options.push({ value: 'CURRENT_TIMESTAMP', label: 'CURRENT_TIMESTAMP' });
    }
    if (UUID_TYPES.has(type) && dbType === 'postgres') {
        options.push({ value: 'gen_random_uuid()', label: 'gen_random_uuid()' });
    }
    if (JSON_TYPES.has(type)) {
        options.push({ value: '{}', label: '{} (Empty object)' }, { value: '[]', label: '[] (Empty array)' });
    }

    options.push({ value: CUSTOM_DEFAULT_VALUE, label: 'Custom value…' });
    return options;
};
