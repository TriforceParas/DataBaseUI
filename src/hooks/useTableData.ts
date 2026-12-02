/**
 * Table Data Hook
 *
 * Manages table data fetching, pagination, sorting, filtering, and query execution.
 * Handles connection string/session resolution and schema caching.
 */

import { useState, useEffect, useCallback, useRef } from 'react';
import { typedConfirmDialog } from '../components/common/dialogService';
import { type Connection, type SortState, type TabResult, type ColumnSchema, type QueryResult } from '../types/index';
import { emptyFilterGroup } from '../features/filters/filterModel';
import { type FilterGroup } from '../types';
import * as api from '../api';

interface UseTableDataProps {
    connection: Connection;
    sessionId?: string | null;
    addLog: (
        query: string,
        status: 'Success' | 'Error',
        table?: string,
        error?: string,
        rows?: number,
        user?: string
    ) => void;
    tableSchemas: Record<string, ColumnSchema[]>;
    setTableSchemas: React.Dispatch<React.SetStateAction<Record<string, ColumnSchema[]>>>;
}

export const useTableData = ({ connection, sessionId, addLog, tableSchemas, setTableSchemas }: UseTableDataProps) => {
    const [results, setResults] = useState<Record<string, TabResult>>({});
    const [paginationMap, setPaginationMap] = useState<
        Record<string, { page: number; pageSize: number; total: number }>
    >({});
    const [sortState, setSortState] = useState<SortState | null>(null);
    const [filtersMap, setFiltersMap] = useState<Record<string, FilterGroup>>({});

    const connectionStringRef = useRef<string | null>(null);
    const paginationMapRef = useRef(paginationMap);
    const sortStateRef = useRef(sortState);
    const filtersMapRef = useRef(filtersMap);
    const tableSchemasRef = useRef(tableSchemas);
    paginationMapRef.current = paginationMap;
    sortStateRef.current = sortState;
    filtersMapRef.current = filtersMap;
    tableSchemasRef.current = tableSchemas;

    const getConnectionString = useCallback(async (): Promise<string> => {
        if (sessionId) return sessionId;
        if (connectionStringRef.current) return connectionStringRef.current;
        const { getConnectionString: getConn } = await import('../utils/connectionHelper');
        const connStr = await getConn(connection.id, connection.database_name);
        connectionStringRef.current = connStr;
        return connStr;
    }, [connection.id, connection.database_name, sessionId]);

    useEffect(() => {
        connectionStringRef.current = null;
    }, [connection.id, connection.database_name]);

    const resetConnectionCache = useCallback(() => {
        connectionStringRef.current = null;
    }, []);

    const initTabResult = (tabId: string) => {
        setResults((prev) => ({
            ...prev,
            [tabId]: { ...prev[tabId], loading: true, error: null, data: prev[tabId]?.data || null },
        }));
    };

    const updateTabResult = (tabId: string, data: Partial<TabResult>) => {
        setResults((prev) => ({ ...prev, [tabId]: { ...prev[tabId], ...data } }));
    };

    const fetchTableData = useCallback(
        async (
            tabId: string,
            tableName: string,
            pageOverride?: number,
            pageSizeOverride?: number,
            filtersOverride?: FilterGroup
        ) => {
            if (tableName.startsWith('Schema: ')) return;

            initTabResult(tabId);

            const currentPag = paginationMapRef.current[tabId] || {
                page: 1,
                pageSize: Math.min(200, connection.query_row_limit),
                total: 0,
            };
            const page = pageOverride !== undefined ? pageOverride : currentPag.page;
            const pageSize = pageSizeOverride !== undefined ? pageSizeOverride : currentPag.pageSize;

            try {
                const connectionString = await getConnectionString();

                if (!tableSchemasRef.current[tableName]) {
                    api.getTableSchema(connectionString, tableName)
                        .then((schema) => {
                            setTableSchemas((prev) => ({ ...prev, [tableName]: schema }));
                        })
                        .catch((err) => console.error('Failed to background fetch schema:', err));
                }

                const currentFilters =
                    filtersOverride !== undefined
                        ? filtersOverride
                        : filtersMapRef.current[tabId] || emptyFilterGroup();

                const response = await api.getTableData(
                    connectionString,
                    tableName,
                    page,
                    pageSize,
                    currentFilters,
                    sortStateRef.current
                        ? { column: sortStateRef.current.column, direction: sortStateRef.current.direction }
                        : null
                );

                let lastRes = response.data;

                if (
                    (!lastRes || !lastRes.columns || lastRes.columns.length === 0) &&
                    tableSchemasRef.current[tableName]
                ) {
                    if (!lastRes) {
                        lastRes = { columns: [], rows: [] };
                    }
                    if (!lastRes.columns || lastRes.columns.length === 0) {
                        lastRes.columns = tableSchemasRef.current[tableName].map((c) => c.name);
                    }
                }

                updateTabResult(tabId, { data: lastRes, allData: [lastRes], loading: false, error: null });
                setPaginationMap((prev) => ({ ...prev, [tabId]: { page, pageSize, total: response.total_count } }));

                addLog(
                    `SELECT * FROM ${tableName}`,
                    'Success',
                    tableName,
                    undefined,
                    lastRes ? lastRes.rows.length : 0,
                    'System'
                );
            } catch (e) {
                console.error('Failed to fetch table data:', e);
                updateTabResult(tabId, { loading: false, error: String(e) });
                addLog(`SELECT * FROM ${tableName}`, 'Error', tableName, String(e), 0, 'System');
            }
        },
        [addLog, connection.query_row_limit, setTableSchemas, getConnectionString]
    );

    const handleRunQuery = useCallback(
        async (tabId: string, query: string, budgetOverrideConfirmation?: string) => {
            if (!query.trim()) return;
            initTabResult(tabId);
            const startedAt = performance.now();

            try {
                const connectionString = await getConnectionString();
                let res: QueryResult[];
                try {
                    res = await api.executeQuery(connectionString, query, budgetOverrideConfirmation);
                } catch (cause) {
                    const message = String(cause);
                    const prefix = 'QUERY_SAFETY_CONFIRMATION_REQUIRED|';
                    if (!message.startsWith(prefix)) throw cause;
                    const [, phrase, reason] = message.split('|', 3);
                    const confirmed = await typedConfirmDialog({
                        title: 'Confirm risky query',
                        message: reason,
                        expected: phrase,
                        confirmLabel: 'Run query',
                        danger: true,
                    });
                    if (!confirmed) {
                        const cancelled = 'Risky query cancelled because the confirmation phrase did not match.';
                        updateTabResult(tabId, { loading: false, error: cancelled });
                        addLog(query, 'Error', undefined, cancelled, 0, 'User');
                        return;
                    }
                    res = await api.executeQuery(connectionString, query, budgetOverrideConfirmation, phrase);
                }
                const lastRes = res.length > 0 ? res[res.length - 1] : null;

                updateTabResult(tabId, {
                    data: lastRes,
                    allData: res,
                    loading: false,
                    error: null,
                    durationMs: Math.round(performance.now() - startedAt),
                });
                addLog(query, 'Success', undefined, undefined, lastRes ? lastRes.rows.length : 0, 'User');
            } catch (e) {
                updateTabResult(tabId, {
                    loading: false,
                    error: String(e),
                    durationMs: Math.round(performance.now() - startedAt),
                });
                addLog(query, 'Error', undefined, String(e), 0, 'User');
            }
        },
        [addLog, getConnectionString]
    );

    const handleSort = useCallback((column: string) => {
        setSortState((prev) => ({
            column,
            direction: prev?.column === column && prev.direction === 'ASC' ? 'DESC' : 'ASC',
        }));
    }, []);

    const updateFilters = useCallback(
        async (tabId: string, tableName: string, filters: FilterGroup) => {
            setFiltersMap((prev) => ({ ...prev, [tabId]: filters }));

            const databaseName = connection.database_name || connection.name || '';
            try {
                if (filters.children.length > 0) {
                    await api.saveTableFilters(connection.id, databaseName, tableName, filters);
                } else {
                    await api.deleteTableFilters(connection.id, databaseName, tableName);
                }
            } catch (e) {
                console.error('Failed to persist filters:', e);
            }
        },
        [connection.id, connection.database_name, connection.name]
    );

    const loadFilters = useCallback(
        async (tabId: string, tableName: string) => {
            const databaseName = connection.database_name || connection.name || '';
            try {
                const filters = await api.getTableFilters(connection.id, databaseName, tableName);
                if (filters) {
                    setFiltersMap((prev) => ({ ...prev, [tabId]: filters }));
                    return filters;
                }
            } catch (e) {
                console.error('Failed to load filters:', e);
            }
            const empty = emptyFilterGroup();
            setFiltersMap((prev) => ({ ...prev, [tabId]: empty }));
            return empty;
        },
        [connection.id, connection.database_name, connection.name]
    );

    return {
        results,
        setResults,
        paginationMap,
        setPaginationMap,
        sortState,
        setSortState,
        handleSort,
        fetchTableData,
        handleRunQuery,
        resetConnectionCache,
        filtersMap,
        setFiltersMap,
        updateFilters,
        loadFilters,
    };
};
