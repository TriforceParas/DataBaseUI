import { invokeCommand } from './client';
import { type SavedQuery } from '../types';

export const listQueries = (connectionId: number, databaseName?: string) =>
    invokeCommand<SavedQuery[]>('list_queries', { connectionId, databaseName });

export const saveQuery = (name: string, query: string, connectionId: number, databaseName?: string) =>
    invokeCommand<number>('save_query', { name, query, connectionId, databaseName });

export const updateQuery = (id: number, name: string, query: string) =>
    invokeCommand<void>('update_query', { id, name, query });

export const deleteQuery = (id: number) => invokeCommand<void>('delete_query', { id });
