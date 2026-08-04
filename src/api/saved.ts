import { invokeCommand } from './client';
import { type SavedFunction, type SavedQuery } from '../types';

export const listQueries = (connectionId: number, databaseName?: string) =>
    invokeCommand<SavedQuery[]>('list_queries', { connectionId, databaseName });

export const saveQuery = (name: string, query: string, connectionId: number, databaseName?: string) =>
    invokeCommand<number>('save_query', { name, query, connectionId, databaseName });

export const updateQuery = (id: number, name: string, query: string) =>
    invokeCommand<void>('update_query', { id, name, query });

export const deleteQuery = (id: number) => invokeCommand<void>('delete_query', { id });

export const listFunctions = (connectionId: number, databaseName?: string) =>
    invokeCommand<SavedFunction[]>('list_functions', { connectionId, databaseName });

export const saveFunction = (name: string, functionBody: string, connectionId: number, databaseName?: string) =>
    invokeCommand<number>('save_function', { name, functionBody, connectionId, databaseName });

export const updateFunction = (id: number, name: string, functionBody: string) =>
    invokeCommand<void>('update_function', { id, name, functionBody });

export const deleteFunction = (id: number) => invokeCommand<void>('delete_function', { id });
