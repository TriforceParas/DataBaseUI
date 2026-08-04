import { invokeCommand } from './client';
import { type ColumnSchema, type FilterGroup, type QueryResult } from '../types';

export interface SortStateAPI {
    column: string;
    direction: string;
}

export interface TableDataResponse {
    data: QueryResult;
    total_count: number;
}

export const getTables = (connectionString: string) => invokeCommand<string[]>('get_tables', { connectionString });

export const getTableData = (
    connectionString: string,
    tableName: string,
    page: number,
    pageSize: number,
    filters: FilterGroup,
    sort?: SortStateAPI | null
) =>
    invokeCommand<TableDataResponse>('get_table_data', {
        connectionString,
        tableName,
        page,
        pageSize,
        filters,
        sort: sort || null,
    });

export const getColumns = (connectionString: string, tableName: string) =>
    invokeCommand<string[]>('get_columns', { connectionString, tableName });

export const getTableSchema = (connectionString: string, tableName: string) =>
    invokeCommand<ColumnSchema[]>('get_table_schema', { connectionString, tableName });

export const executeQuery = (
    connectionString: string,
    query: string,
    budgetOverrideConfirmation?: string,
    safetyConfirmation?: string
) =>
    invokeCommand<QueryResult[]>('execute_query', {
        connectionString,
        query,
        budgetOverrideConfirmation,
        ...(safetyConfirmation === undefined ? {} : { safetyConfirmation }),
    });

export const truncateTable = (connectionString: string, tableName: string) =>
    invokeCommand<void>('truncate_table', { connectionString, tableName });

export const dropTable = (connectionString: string, tableName: string) =>
    invokeCommand<void>('drop_table', { connectionString, tableName });

export interface DuplicateTableInput {
    connectionString: string;
    sourceTable: string;
    newTable: string;
    includeData: boolean;
}

export const duplicateTable = (input: DuplicateTableInput) => invokeCommand<void>('duplicate_table', input);
