import { invokeCommand } from './client';

export const getDatabases = (connectionString: string) =>
    invokeCommand<string[]>('get_databases', { connectionString });

export const createDatabase = (connectionString: string, databaseName: string) =>
    invokeCommand<void>('create_database', { connectionString, databaseName });

export const duplicateDatabase = (connectionString: string, sourceDatabase: string, targetDatabase: string) =>
    invokeCommand<void>('duplicate_database', { connectionString, sourceDatabase, targetDatabase });

export const deleteDatabase = (connectionString: string, databaseName: string) =>
    invokeCommand<void>('delete_database', { connectionString, databaseName });

export const exportSchema = (connectionString: string, directoryPath: string) =>
    invokeCommand<string>('export_schema', { connectionString, directoryPath });

export const importSchema = (connectionString: string, directoryPath: string) =>
    invokeCommand<string>('import_schema', { connectionString, directoryPath });

export interface CreateTableInput {
    connectionString: string;
    tableName: string;
    columns: unknown[];
    foreignKeys: unknown[];
}

export const createTable = (input: CreateTableInput) => invokeCommand<void>('create_table', input);
