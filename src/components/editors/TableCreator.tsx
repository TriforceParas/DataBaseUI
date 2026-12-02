import React, { useState, useEffect, useRef, useCallback } from 'react';
import styles from '../../styles/TableCreator.module.css';
import {
    RiAddLine,
    RiDeleteBinLine,
    RiKey2Line,
    RiCloseLine,
    RiSaveLine,
    RiFingerprintLine,
    RiRefreshLine,
} from 'react-icons/ri';
import { type PendingChange, type Connection } from '../../types/index';
import * as api from '../../api';
import { ThemedSelect } from '../common';
import {
    CUSTOM_DEFAULT_VALUE,
    getDefaultValueOptions,
    isGeneratedColumnType,
    supportsAutoIncrementDefault,
} from '../../features/schema/defaultValueOptions';

export interface ColumnDef {
    name: string;
    type: string;
    length: string;
    defaultValue: string;
    isNullable: boolean;
    isPrimaryKey: boolean;
    isAutoIncrement: boolean;
    isUnique: boolean;
}

export interface ForeignKeyDef {
    column: string;
    refTable: string;
    refColumn: string;
    onDelete: string;
    onUpdate: string;
}

export interface TableCreatorState {
    tableName: string;
    columns: ColumnDef[];
    foreignKeys: ForeignKeyDef[];
}

interface TableCreatorProps {
    connection: Connection;
    onSuccess: () => void;
    mode?: 'create' | 'edit';
    initialState?: TableCreatorState;
    onStateChange?: (state: TableCreatorState) => void;
    originalColumns?: ColumnDef[]; // Original columns for edit mode - used for visual change tracking
    onSchemaChange?: (changes: PendingChange[]) => void; // For adding schema changes to changelog
    tabId?: string; // Tab ID for changelog tracking
}

const INITIAL_ID_TYPES: Record<Connection['db_type'], string> = {
    mysql: 'INT',
    postgres: 'SERIAL',
    sqlite: 'INTEGER',
    mssql: 'INT',
    oracle: 'NUMBER',
};

const NEW_COLUMN_TYPES: Record<Connection['db_type'], string> = {
    mysql: 'TEXT',
    postgres: 'TEXT',
    sqlite: 'TEXT',
    mssql: 'TEXT',
    oracle: 'VARCHAR2',
};

const createDefaultState = (dbType: Connection['db_type']): TableCreatorState => {
    const supportsGeneratedId = dbType === 'mysql' || dbType === 'postgres' || dbType === 'sqlite';
    return {
        tableName: '',
        columns: [
            {
                name: 'id',
                type: INITIAL_ID_TYPES[dbType],
                length: '',
                defaultValue: supportsGeneratedId ? 'AUTO_INCREMENT' : '',
                isNullable: false,
                isPrimaryKey: true,
                isAutoIncrement: supportsGeneratedId,
                isUnique: true,
            },
        ],
        foreignKeys: [],
    };
};

// Database-specific column types
const COLUMN_TYPES = {
    mysql: [
        { value: 'INT', label: 'INT' },
        { value: 'BIGINT', label: 'BIGINT' },
        { value: 'SMALLINT', label: 'SMALLINT' },
        { value: 'TINYINT', label: 'TINYINT' },
        { value: 'VARCHAR', label: 'VARCHAR' },
        { value: 'CHAR', label: 'CHAR' },
        { value: 'TEXT', label: 'TEXT' },
        { value: 'MEDIUMTEXT', label: 'MEDIUMTEXT' },
        { value: 'LONGTEXT', label: 'LONGTEXT' },
        { value: 'DECIMAL', label: 'DECIMAL' },
        { value: 'FLOAT', label: 'FLOAT' },
        { value: 'DOUBLE', label: 'DOUBLE' },
        { value: 'BOOLEAN', label: 'BOOLEAN' },
        { value: 'DATE', label: 'DATE' },
        { value: 'DATETIME', label: 'DATETIME' },
        { value: 'TIMESTAMP', label: 'TIMESTAMP' },
        { value: 'TIME', label: 'TIME' },
        { value: 'BLOB', label: 'BLOB' },
        { value: 'JSON', label: 'JSON' },
    ],
    postgres: [
        { value: 'INTEGER', label: 'INTEGER' },
        { value: 'BIGINT', label: 'BIGINT' },
        { value: 'SMALLINT', label: 'SMALLINT' },
        { value: 'SERIAL', label: 'SERIAL' },
        { value: 'BIGSERIAL', label: 'BIGSERIAL' },
        { value: 'VARCHAR', label: 'VARCHAR' },
        { value: 'CHAR', label: 'CHAR' },
        { value: 'TEXT', label: 'TEXT' },
        { value: 'NUMERIC', label: 'NUMERIC' },
        { value: 'REAL', label: 'REAL' },
        { value: 'DOUBLE PRECISION', label: 'DOUBLE PRECISION' },
        { value: 'BOOLEAN', label: 'BOOLEAN' },
        { value: 'DATE', label: 'DATE' },
        { value: 'TIMESTAMP', label: 'TIMESTAMP' },
        { value: 'TIMESTAMPTZ', label: 'TIMESTAMPTZ' },
        { value: 'TIME', label: 'TIME' },
        { value: 'BYTEA', label: 'BYTEA' },
        { value: 'JSON', label: 'JSON' },
        { value: 'JSONB', label: 'JSONB' },
        { value: 'UUID', label: 'UUID' },
    ],
    sqlite: [
        { value: 'INTEGER', label: 'INTEGER' },
        { value: 'TEXT', label: 'TEXT' },
        { value: 'REAL', label: 'REAL' },
        { value: 'BLOB', label: 'BLOB' },
        { value: 'NUMERIC', label: 'NUMERIC' },
    ],
    mssql: [
        { value: 'INT', label: 'INT' },
        { value: 'BIGINT', label: 'BIGINT' },
        { value: 'SMALLINT', label: 'SMALLINT' },
        { value: 'BIT', label: 'BIT' },
        { value: 'NVARCHAR', label: 'NVARCHAR' },
        { value: 'VARCHAR', label: 'VARCHAR' },
        { value: 'NCHAR', label: 'NCHAR' },
        { value: 'TEXT', label: 'TEXT' },
        { value: 'DECIMAL', label: 'DECIMAL' },
        { value: 'FLOAT', label: 'FLOAT' },
        { value: 'DATE', label: 'DATE' },
        { value: 'DATETIME2', label: 'DATETIME2' },
        { value: 'DATETIMEOFFSET', label: 'DATETIMEOFFSET' },
        { value: 'UNIQUEIDENTIFIER', label: 'UNIQUEIDENTIFIER' },
        { value: 'VARBINARY', label: 'VARBINARY' },
    ],
    oracle: [
        { value: 'NUMBER', label: 'NUMBER' },
        { value: 'BINARY_FLOAT', label: 'BINARY_FLOAT' },
        { value: 'BINARY_DOUBLE', label: 'BINARY_DOUBLE' },
        { value: 'VARCHAR2', label: 'VARCHAR2' },
        { value: 'NVARCHAR2', label: 'NVARCHAR2' },
        { value: 'CHAR', label: 'CHAR' },
        { value: 'CLOB', label: 'CLOB' },
        { value: 'BLOB', label: 'BLOB' },
        { value: 'RAW', label: 'RAW' },
        { value: 'DATE', label: 'DATE' },
        { value: 'TIMESTAMP', label: 'TIMESTAMP' },
        { value: 'TIMESTAMP WITH TIME ZONE', label: 'TIMESTAMP WITH TIME ZONE' },
    ],
};

export const TableCreator: React.FC<TableCreatorProps> = ({
    connection,
    onSuccess,
    mode = 'create',
    initialState,
    onStateChange,
    originalColumns,
    onSchemaChange,
}) => {
    const [tableName, setTableName] = useState(initialState?.tableName ?? '');
    const [columns, setColumns] = useState<ColumnDef[]>(
        () => initialState?.columns ?? createDefaultState(connection.db_type).columns
    );
    const [foreignKeys, setForeignKeys] = useState<ForeignKeyDef[]>(initialState?.foreignKeys ?? []);
    const [availableTables, setAvailableTables] = useState<string[]>([]);
    const [refTableColumns, setRefTableColumns] = useState<Record<string, string[]>>({});

    // Track columns marked for deletion (by name) - only for edit mode
    const [deletedColumns, setDeletedColumns] = useState<Set<string>>(new Set());

    const [error, setError] = useState<string | null>(null);

    // Use ref to avoid infinite loop - only notify parent when state actually changes
    const onStateChangeRef = useRef(onStateChange);
    onStateChangeRef.current = onStateChange;

    const isFirstRender = useRef(true);

    // Track original columns reference to detect when parent updates it (after schema confirmation)
    const prevOriginalColumnsRef = useRef(originalColumns);

    useEffect(() => {
        if (mode === 'edit' && originalColumns && prevOriginalColumnsRef.current !== originalColumns) {
            if (deletedColumns.size > 0) {
                setColumns((prev) => prev.filter((c) => !deletedColumns.has(c.name)));
            }

            setDeletedColumns(new Set());
            prevOriginalColumnsRef.current = originalColumns;
        } else if (mode === 'edit' && originalColumns && !prevOriginalColumnsRef.current) {
            prevOriginalColumnsRef.current = originalColumns;
        }
    }, [originalColumns, mode, deletedColumns]);

    useEffect(() => {
        if (isFirstRender.current) {
            isFirstRender.current = false;
            return;
        }
        if (onStateChangeRef.current) {
            onStateChangeRef.current({ tableName, columns, foreignKeys });
        }
    }, [tableName, columns, foreignKeys]);

    const addColumn = () => {
        setColumns([
            ...columns,
            {
                name: '',
                type: NEW_COLUMN_TYPES[connection.db_type],
                length: '',
                defaultValue: '',
                isNullable: true,
                isPrimaryKey: false,
                isAutoIncrement: false,
                isUnique: false,
            },
        ]);
    };

    const removeColumn = (idx: number) => {
        const col = columns[idx];
        if (mode === 'edit' && originalColumns?.find((oc) => oc.name === col.name)) {
            setDeletedColumns((prev) => new Set([...prev, col.name]));
        } else {
            const newCols = [...columns];
            newCols.splice(idx, 1);
            setColumns(newCols);
        }
    };

    const recoverColumn = (colName: string) => {
        setDeletedColumns((prev) => {
            const newSet = new Set(prev);
            newSet.delete(colName);
            return newSet;
        });
    };

    const updateColumn = <K extends keyof ColumnDef>(idx: number, field: K, value: ColumnDef[K]) => {
        setColumns((currentColumns) => {
            const currentColumn = currentColumns[idx];
            if (!currentColumn) return currentColumns;

            const nextColumn: ColumnDef = { ...currentColumn, [field]: value };
            const generatedType = isGeneratedColumnType(connection.db_type, nextColumn.type);

            if (field === 'type') {
                const compatibleDefaults = getDefaultValueOptions({
                    dbType: connection.db_type,
                    columnType: nextColumn.type,
                    isNullable: nextColumn.isNullable,
                    isPrimaryKey: nextColumn.isPrimaryKey,
                });
                if (generatedType) {
                    nextColumn.defaultValue = 'AUTO_INCREMENT';
                    nextColumn.isAutoIncrement = true;
                } else {
                    const defaultStillApplies = compatibleDefaults.some(
                        (option) => option.value === nextColumn.defaultValue
                    );
                    if (currentColumn.type !== nextColumn.type && !defaultStillApplies) {
                        nextColumn.defaultValue = '';
                    }
                    nextColumn.isAutoIncrement =
                        nextColumn.defaultValue === 'AUTO_INCREMENT' &&
                        nextColumn.isPrimaryKey &&
                        supportsAutoIncrementDefault(connection.db_type, nextColumn.type);
                }
            }

            if (field === 'isNullable' && value === false && nextColumn.defaultValue === 'NULL') {
                nextColumn.defaultValue = '';
            }

            if (
                field === 'isPrimaryKey' &&
                value === false &&
                nextColumn.defaultValue === 'AUTO_INCREMENT' &&
                !generatedType
            ) {
                nextColumn.defaultValue = '';
                nextColumn.isAutoIncrement = false;
            }

            if (field === 'defaultValue') {
                nextColumn.isAutoIncrement =
                    value === 'AUTO_INCREMENT' &&
                    (generatedType ||
                        (nextColumn.isPrimaryKey && supportsAutoIncrementDefault(connection.db_type, nextColumn.type)));
            }

            const nextColumns = [...currentColumns];
            nextColumns[idx] = nextColumn;
            return nextColumns;
        });
    };

    const getDialect = () => {
        if (connection.db_type === 'mysql') return 'mysql';
        if (connection.db_type === 'postgres') return 'postgres';
        return 'sqlite';
    };

    const getConnectionString = useCallback(async (): Promise<string> => {
        return await api.getConnectionString(connection.id, connection.database_name);
    }, [connection.id, connection.database_name]);

    useEffect(() => {
        const fetchTables = async () => {
            try {
                const connectionString = await getConnectionString();
                const tables = await api.getTables(connectionString);
                setAvailableTables(tables);
            } catch (e) {
                console.error('Failed to fetch tables', e);
            }
        };
        fetchTables();
    }, [connection.id, connection.database_name, getConnectionString]);

    const fetchColumnsForTable = async (tableName: string) => {
        if (refTableColumns[tableName]) return;
        try {
            const connectionString = await getConnectionString();
            const cols = await api.getColumns(connectionString, tableName);
            setRefTableColumns((prev) => ({ ...prev, [tableName]: cols }));
        } catch (e) {
            console.error('Failed to fetch columns', e);
        }
    };

    const addForeignKey = () => {
        setForeignKeys([
            ...foreignKeys,
            { column: '', refTable: '', refColumn: '', onDelete: 'NO ACTION', onUpdate: 'NO ACTION' },
        ]);
    };

    const removeForeignKey = (idx: number) => {
        const newFks = [...foreignKeys];
        newFks.splice(idx, 1);
        setForeignKeys(newFks);
    };

    const updateForeignKey = <K extends keyof ForeignKeyDef>(idx: number, field: K, value: ForeignKeyDef[K]) => {
        const newFks = [...foreignKeys];
        newFks[idx] = { ...newFks[idx], [field]: value };

        if (field === 'refTable') {
            fetchColumnsForTable(String(value));
            newFks[idx].refColumn = '';
        }

        setForeignKeys(newFks);
    };

    const handleCreate = async () => {
        setError(null);
        if (!tableName) {
            setError('Table name is required');
            return;
        }
        if (columns.length === 0) {
            setError('At least one column is required');
            return;
        }

        const dialect = getDialect();
        const q = dialect === 'mysql' ? '`' : '"';

        // Helper to build column definition
        const buildColumnDef = (col: ColumnDef) => {
            // Ensure type is not empty - default to TEXT if missing
            let typeStr = col.type || 'TEXT';

            // Add length/precision for applicable types
            if (['VARCHAR', 'CHAR', 'DECIMAL', 'NUMERIC'].includes(typeStr) && col.length && col.length !== 'N/A') {
                typeStr = `${typeStr}(${col.length})`;
            }

            let def = `${q}${col.name}${q} ${typeStr}`;

            if (col.isPrimaryKey) {
                def += ' PRIMARY KEY';
                if (col.defaultValue === 'AUTO_INCREMENT') {
                    if (dialect === 'mysql') def += ' AUTO_INCREMENT';
                    else if (dialect === 'sqlite' && col.type === 'INTEGER') def += ' AUTOINCREMENT';
                    // PostgreSQL uses SERIAL types handled in type itself
                }
            }

            if (!col.isNullable && !col.isPrimaryKey) def += ' NOT NULL';
            if (col.isUnique && !col.isPrimaryKey) def += ' UNIQUE';

            if (col.defaultValue && col.defaultValue !== '' && col.defaultValue !== 'AUTO_INCREMENT') {
                const isNum = !isNaN(Number(col.defaultValue));
                const isSqlFunc = [
                    'CURRENT_DATE',
                    'CURRENT_TIME',
                    'CURRENT_TIMESTAMP',
                    'NULL',
                    'TRUE',
                    'FALSE',
                    'gen_random_uuid()',
                ].includes(col.defaultValue);
                def += ` DEFAULT ${isNum || isSqlFunc ? col.defaultValue : `'${col.defaultValue}'`}`;
            }

            return def;
        };

        try {
            if (mode === 'edit' && originalColumns) {
                // Edit mode: Add changes to changelog (not immediate execution)
                const originalColNames = new Set(originalColumns.map((c) => c.name));

                // Use deletedColumns state directly for columns to remove
                const columnsToRemove = originalColumns.filter((c) => deletedColumns.has(c.name));

                // Find new columns (in current but not in original, and not deleted)
                const columnsToAdd = columns.filter(
                    (c) => !originalColNames.has(c.name) && !deletedColumns.has(c.name)
                );

                const pendingChanges: PendingChange[] = [];

                // Generate DROP COLUMN pending changes
                columnsToRemove.forEach((col, idx) => {
                    const dropQuery =
                        dialect === 'mysql'
                            ? `ALTER TABLE ${q}${tableName}${q} DROP COLUMN ${q}${col.name}${q}`
                            : `ALTER TABLE ${q}${tableName}${q} DROP COLUMN ${q}${col.name}${q}`;
                    pendingChanges.push({
                        type: 'DROP_COLUMN',
                        tableName,
                        rowIndex: idx,
                        column: col.name,
                        rowData: col,
                        generatedSql: dropQuery,
                    });
                });

                // Generate ADD COLUMN pending changes
                columnsToAdd.forEach((col, idx) => {
                    const colDef = buildColumnDef(col);
                    const addColDef = colDef
                        .replace(' PRIMARY KEY', '')
                        .replace(' AUTO_INCREMENT', '')
                        .replace(' AUTOINCREMENT', '');
                    const addQuery = `ALTER TABLE ${q}${tableName}${q} ADD COLUMN ${addColDef}`;
                    pendingChanges.push({
                        type: 'ADD_COLUMN',
                        tableName,
                        rowIndex: idx,
                        column: col.name,
                        rowData: col,
                        generatedSql: addQuery,
                    });
                });

                if (pendingChanges.length === 0) {
                    if (onSchemaChange) {
                        onSchemaChange([]);
                    }
                    setError('No changes detected');
                    return;
                }

                // Pass to parent via callback (adds to changelog) - parent should handle deduplication
                if (onSchemaChange) {
                    onSchemaChange(pendingChanges);
                }
                // Don't call onSuccess() - keep tab open
            } else {
                // Create mode: Use backend create_table command
                const mappedColumns = columns.map((col) => {
                    let typeName = col.type || 'TEXT';

                    // Add precision/length for applicable types
                    if (
                        ['VARCHAR', 'CHAR', 'DECIMAL', 'NUMERIC'].includes(typeName) &&
                        col.length &&
                        col.length !== 'N/A'
                    ) {
                        typeName = `${typeName}(${col.length})`;
                    }

                    // For PostgreSQL, SERIAL/BIGSERIAL types imply auto-increment
                    const isSerialType = ['SERIAL', 'BIGSERIAL', 'SMALLSERIAL'].includes(col.type.toUpperCase());
                    const isAutoIncrement =
                        connection.db_type === 'postgres'
                            ? isSerialType
                            : col.isAutoIncrement || col.defaultValue === 'AUTO_INCREMENT';

                    return {
                        name: col.name,
                        type_name: typeName,
                        is_nullable: col.isNullable,
                        is_primary_key: col.isPrimaryKey,
                        is_auto_increment: isAutoIncrement,
                        is_unique: col.isUnique,
                        default_value: col.defaultValue || null,
                        foreign_key: null,
                    };
                });

                const mappedFKs = foreignKeys
                    .filter((fk) => fk.column && fk.refTable && fk.refColumn)
                    .map((fk) => ({
                        column: fk.column,
                        refTable: fk.refTable,
                        refColumn: fk.refColumn,
                        onDelete: fk.onDelete,
                        onUpdate: fk.onUpdate,
                    }));

                const connectionString = await getConnectionString();
                await api.createTable({
                    connectionString,
                    tableName,
                    columns: mappedColumns,
                    foreignKeys: mappedFKs,
                });

                onSuccess();
            }
        } catch (e) {
            console.error(e);
            setError(String(e));
        }
    };

    return (
        <div className={styles.container}>
            {/* Content */}
            <div className={styles.section}>
                {/* Table Name with Action Button */}
                <div style={{ marginBottom: '2rem' }}>
                    <label className={styles.label}>Table Name</label>
                    <div style={{ display: 'flex', gap: '0.75rem', alignItems: 'center' }}>
                        <input
                            className={styles.mainInput}
                            value={tableName}
                            onChange={(e) => setTableName(e.target.value)}
                            placeholder="Enter table name..."
                            style={{ flex: 1 }}
                        />
                        <button className={styles.saveButton} onClick={handleCreate}>
                            {mode === 'edit' ? (
                                <>
                                    <RiSaveLine size={14} /> Save Changes
                                </>
                            ) : (
                                <>
                                    <RiAddLine size={14} /> Create Table
                                </>
                            )}
                        </button>
                    </div>
                    {error && (
                        <span style={{ color: '#ef4444', fontSize: '0.85rem', marginTop: '0.5rem', display: 'block' }}>
                            {error}
                        </span>
                    )}
                </div>

                {/* Columns */}
                <div style={{ marginBottom: '2rem' }}>
                    <label className={styles.label}>Columns</label>

                    <div className={styles.columnsHeader}>
                        <div>#</div>
                        <div>Name</div>
                        <div>Type</div>
                        <div>Length/Size</div>
                        <div>Default Value</div>
                        <div>Constraints</div>
                        <div></div>
                    </div>

                    <div style={{ display: 'flex', flexDirection: 'column' }}>
                        {columns.map((col, idx) => {
                            // Determine column status for visual indicators
                            const isNewColumn =
                                mode === 'edit' &&
                                originalColumns &&
                                !originalColumns.find((oc) => oc.name === col.name);
                            const isDeletedColumn = mode === 'edit' && deletedColumns.has(col.name);
                            const rowStyle: React.CSSProperties = {
                                ...(isDeletedColumn
                                    ? {
                                          backgroundColor: 'rgba(239, 68, 68, 0.15)',
                                          borderLeft: '3px solid #ef4444',
                                          opacity: 0.7,
                                      }
                                    : isNewColumn
                                      ? {
                                            backgroundColor: 'rgba(34, 197, 94, 0.15)',
                                            borderLeft: '3px solid #22c55e',
                                        }
                                      : {}),
                            };
                            const defaultValueOptions = getDefaultValueOptions({
                                dbType: connection.db_type,
                                columnType: col.type,
                                isNullable: col.isNullable,
                                isPrimaryKey: col.isPrimaryKey,
                            });
                            const usesPresetDefault = defaultValueOptions.some(
                                (option) => option.value === col.defaultValue
                            );

                            return (
                                <div key={idx} className={styles.columnRow} style={rowStyle}>
                                    <div style={{ opacity: 0.5, textAlign: 'center' }}>{idx + 1}</div>

                                    {/* Name */}
                                    <input
                                        className={styles.rowInput}
                                        value={col.name}
                                        onChange={(e) => updateColumn(idx, 'name', e.target.value)}
                                        placeholder="column_name"
                                    />

                                    {/* Type */}
                                    <ThemedSelect
                                        value={col.type}
                                        options={COLUMN_TYPES[connection.db_type]}
                                        ariaLabel={`Data type for ${col.name || `column ${idx + 1}`}`}
                                        compact
                                        onChange={(value) => updateColumn(idx, 'type', value)}
                                    />

                                    {/* Parameters (Length/Size) */}
                                    <input
                                        className={styles.rowInput}
                                        value={col.length}
                                        onChange={(e) => updateColumn(idx, 'length', e.target.value)}
                                        placeholder={
                                            ['VARCHAR', 'CHAR', 'DECIMAL', 'NUMERIC'].includes(col.type)
                                                ? 'precision'
                                                : 'N/A'
                                        }
                                        disabled={!['VARCHAR', 'CHAR', 'DECIMAL', 'NUMERIC'].includes(col.type)}
                                    />

                                    {/* Default Value */}
                                    <div>
                                        {usesPresetDefault ? (
                                            <ThemedSelect
                                                value={col.defaultValue}
                                                options={defaultValueOptions}
                                                ariaLabel={`Default value for ${col.name || `column ${idx + 1}`}`}
                                                compact
                                                onChange={(value) => {
                                                    if (value === CUSTOM_DEFAULT_VALUE) {
                                                        updateColumn(idx, 'defaultValue', ' ');
                                                    } else {
                                                        updateColumn(idx, 'defaultValue', value);
                                                    }
                                                }}
                                            />
                                        ) : (
                                            <div style={{ position: 'relative', width: '100%' }}>
                                                <input
                                                    className={styles.rowInput}
                                                    value={col.defaultValue === ' ' ? '' : col.defaultValue}
                                                    onChange={(e) => updateColumn(idx, 'defaultValue', e.target.value)}
                                                    placeholder="Enter default..."
                                                    autoFocus
                                                    onBlur={(e) => {
                                                        if (!e.target.value) {
                                                            updateColumn(idx, 'defaultValue', '');
                                                        }
                                                    }}
                                                />
                                                <div
                                                    onClick={() => updateColumn(idx, 'defaultValue', '')}
                                                    style={{
                                                        position: 'absolute',
                                                        right: '4px',
                                                        top: '50%',
                                                        transform: 'translateY(-50%)',
                                                        cursor: 'pointer',
                                                        opacity: 0.5,
                                                    }}
                                                    title="Clear"
                                                >
                                                    <RiCloseLine size={12} />
                                                </div>
                                            </div>
                                        )}
                                    </div>

                                    {/* Constraints */}
                                    <div className={styles.constraintsGroup}>
                                        <label className={styles.constraintLabel} title="Primary Key">
                                            <input
                                                type="checkbox"
                                                checked={col.isPrimaryKey}
                                                onChange={(e) => updateColumn(idx, 'isPrimaryKey', e.target.checked)}
                                            />
                                            <RiKey2Line size={12} className={styles.constraintIcon} /> PK
                                        </label>

                                        <label className={styles.constraintLabel} title="Unique">
                                            <input
                                                type="checkbox"
                                                checked={col.isUnique}
                                                onChange={(e) => updateColumn(idx, 'isUnique', e.target.checked)}
                                            />
                                            <RiFingerprintLine size={12} className={styles.constraintIcon} /> Unique
                                        </label>
                                        <label className={styles.constraintLabel} title="Nullable">
                                            <input
                                                type="checkbox"
                                                checked={col.isNullable}
                                                onChange={(e) => updateColumn(idx, 'isNullable', e.target.checked)}
                                            />
                                            <span style={{ fontSize: '0.9rem', opacity: 0.7 }}>?</span> Nullable
                                        </label>
                                    </div>

                                    {/* Remove/Recover Button */}
                                    {isDeletedColumn ? (
                                        <button
                                            className={styles.iconButton}
                                            onClick={() => recoverColumn(col.name)}
                                            style={{ color: '#22c55e' }}
                                            title="Recover Column"
                                        >
                                            <RiRefreshLine size={16} />
                                        </button>
                                    ) : (
                                        <button
                                            className={styles.iconButton}
                                            onClick={() => removeColumn(idx)}
                                            style={{ color: '#ef4444' }}
                                            title="Delete Column"
                                        >
                                            <RiDeleteBinLine size={16} />
                                        </button>
                                    )}
                                </div>
                            );
                        })}
                    </div>

                    <button className={styles.addColumnBtn} onClick={addColumn}>
                        <RiAddLine size={16} /> Add Column
                    </button>
                </div>

                {/* Foreign Keys */}
                <div style={{ marginBottom: '2rem' }}>
                    <label className={styles.label}>Foreign Keys</label>

                    <div
                        className={styles.columnsHeader}
                        style={{ gridTemplateColumns: '40px 1fr 1fr 1fr 0.8fr 0.8fr 40px' }}
                    >
                        <div>#</div>
                        <div>Column</div>
                        <div>Ref Table</div>
                        <div>Ref Column</div>
                        <div>On Delete</div>
                        <div>On Update</div>
                        <div></div>
                    </div>

                    <div style={{ display: 'flex', flexDirection: 'column' }}>
                        {foreignKeys.map((fk, idx) => (
                            <div
                                key={idx}
                                className={styles.columnRow}
                                style={{ gridTemplateColumns: '40px 1fr 1fr 1fr 0.8fr 0.8fr 40px' }}
                            >
                                <div style={{ opacity: 0.5, textAlign: 'center' }}>{idx + 1}</div>

                                <select
                                    className={styles.rowSelect}
                                    value={fk.column}
                                    onChange={(e) => updateForeignKey(idx, 'column', e.target.value)}
                                >
                                    <option value="">Select Col...</option>
                                    {columns
                                        .filter((c) => c.name)
                                        .map((c) => (
                                            <option key={c.name} value={c.name}>
                                                {c.name}
                                            </option>
                                        ))}
                                </select>

                                <select
                                    className={styles.rowSelect}
                                    value={fk.refTable}
                                    onChange={(e) => updateForeignKey(idx, 'refTable', e.target.value)}
                                >
                                    <option value="">Select Table...</option>
                                    {availableTables.map((t) => (
                                        <option key={t} value={t}>
                                            {t}
                                        </option>
                                    ))}
                                </select>

                                <select
                                    className={styles.rowSelect}
                                    value={fk.refColumn}
                                    onChange={(e) => updateForeignKey(idx, 'refColumn', e.target.value)}
                                    disabled={!fk.refTable}
                                >
                                    <option value="">Ref Col...</option>
                                    {(refTableColumns[fk.refTable] || []).map((c) => (
                                        <option key={c} value={c}>
                                            {c}
                                        </option>
                                    ))}
                                </select>

                                <select
                                    className={styles.rowSelect}
                                    value={fk.onDelete}
                                    onChange={(e) => updateForeignKey(idx, 'onDelete', e.target.value)}
                                >
                                    <option value="NO ACTION">No Action</option>
                                    <option value="CASCADE">Cascade</option>
                                    <option value="SET NULL">Set Null</option>
                                    <option value="RESTRICT">Restrict</option>
                                </select>

                                <select
                                    className={styles.rowSelect}
                                    value={fk.onUpdate}
                                    onChange={(e) => updateForeignKey(idx, 'onUpdate', e.target.value)}
                                >
                                    <option value="NO ACTION">No Action</option>
                                    <option value="CASCADE">Cascade</option>
                                    <option value="SET NULL">Set Null</option>
                                    <option value="RESTRICT">Restrict</option>
                                </select>

                                <button
                                    className={styles.iconButton}
                                    onClick={() => removeForeignKey(idx)}
                                    style={{ color: '#ef4444' }}
                                    title="Delete FK"
                                >
                                    <RiDeleteBinLine size={16} />
                                </button>
                            </div>
                        ))}
                    </div>

                    <button className={styles.addColumnBtn} onClick={addForeignKey}>
                        <RiAddLine size={16} /> Add Foreign Key
                    </button>
                </div>
            </div>
        </div>
    );
};
