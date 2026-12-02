/**
 * Saved Items Hook
 *
 * Manages saved queries per connection/database.
 * Provides CRUD operations with backend persistence.
 */

import { useState, useEffect, useCallback } from 'react';
import { type Connection, type SavedQuery } from '../types/index';
import * as api from '../api';

export const useSavedItems = (connection: Connection) => {
    const [savedQueries, setSavedQueries] = useState<SavedQuery[]>([]);

    const fetchSavedItems = useCallback(async () => {
        try {
            const queries = await api.listQueries(connection.id, connection.database_name || undefined);
            setSavedQueries(queries);
        } catch (e) {
            console.error('Failed to load saved items:', e);
        }
    }, [connection.id, connection.database_name]);

    useEffect(() => {
        fetchSavedItems();
    }, [fetchSavedItems]);

    const saveQuery = async (name: string, query: string): Promise<number | null> => {
        try {
            const savedId = await api.saveQuery(name, query, connection.id, connection.database_name || undefined);
            fetchSavedItems();
            return savedId;
        } catch (e) {
            console.error('Failed to save query:', e);
            throw e;
        }
    };

    const deleteQuery = async (id: number) => {
        try {
            await api.deleteQuery(id);
            fetchSavedItems();
        } catch (e) {
            console.error('Failed to delete query:', e);
            throw e;
        }
    };

    const updateQuery = async (id: number, name: string, query: string) => {
        try {
            await api.updateQuery(id, name, query);
            fetchSavedItems();
        } catch (e) {
            console.error('Failed to update query:', e);
            throw e;
        }
    };

    return {
        savedQueries,
        fetchSavedItems,
        saveQuery,
        deleteQuery,
        updateQuery,
    };
};
