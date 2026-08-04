import { invokeCommand } from './client';
import { type FilterGroup } from '../types';

export const saveTableFilters = (connectionId: number, databaseName: string, tableName: string, filters: FilterGroup) =>
    invokeCommand<void>('save_table_filters', { connectionId, databaseName, tableName, filters });

export const getTableFilters = (connectionId: number, databaseName: string, tableName: string) =>
    invokeCommand<FilterGroup>('get_table_filters', { connectionId, databaseName, tableName });

export const deleteTableFilters = (connectionId: number, databaseName: string, tableName: string) =>
    invokeCommand<void>('delete_table_filters', { connectionId, databaseName, tableName });
