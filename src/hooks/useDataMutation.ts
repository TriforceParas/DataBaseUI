/**
 * Data Mutation Hook
 *
 * Handles data editing panel submissions for both INSERT and UPDATE operations.
 * Converts panel data to pending changes for batch commit.
 */

import { useCallback, useRef } from 'react';
import { alertDialog } from '../components/common/dialogService';
import * as api from '../api';
import {
    type BatchChange,
    type ColumnSchema,
    type Connection,
    type PendingChange,
    type TabItem,
    type TableDataState,
} from '../types/index';
import { getRowIdentifier } from '../utils/rowIdentifiers';

interface UseDataMutationProps {
    activeTab: TabItem | undefined;
    results: Record<string, TableDataState>;
    selectedIndices: Set<number>;
    connection: Connection;
    tableSchemas: Record<string, ColumnSchema[]>;
    setPendingChanges: React.Dispatch<React.SetStateAction<Record<string, PendingChange[]>>>;
    setShowEditWindow: (show: boolean) => void;
    fetchTableData: (tableId: string, tableName: string) => Promise<void>;
    addLog: (
        query: string,
        status: 'Success' | 'Error',
        table?: string,
        error?: string,
        rows?: number,
        user?: string
    ) => void;
}

export const useDataMutation = ({
    activeTab,
    results,
    selectedIndices,
    connection,
    tableSchemas,
    setPendingChanges,
    setShowEditWindow,
    fetchTableData,
    addLog,
}: UseDataMutationProps) => {
    const connectionStringRef = useRef<string | null>(null);

    const getConnectionString = useCallback(async (): Promise<string> => {
        if (connectionStringRef.current) return connectionStringRef.current;
        const connStr = await api.getConnectionString(connection.id, connection.database_name);
        connectionStringRef.current = connStr;
        return connStr;
    }, [connection.id, connection.database_name]);

    const handlePanelSubmit = useCallback(
        async (data: Record<string, string>[]) => {
            if (!activeTab || activeTab.type !== 'table') return;

            const isEditMode = selectedIndices.size > 0;

            if (isEditMode) {
                const indices = Array.from(selectedIndices).sort((a, b) => a - b);
                const currentData = results[activeTab.id]?.data;
                if (!currentData) return;

                const cols = currentData.columns;
                const connectionString = await getConnectionString();
                const schema =
                    tableSchemas[activeTab.title] || (await api.getTableSchema(connectionString, activeTab.title));

                const newChanges: PendingChange[] = [];

                data.forEach((newRow, i) => {
                    const rowIndex = indices[i];
                    if (rowIndex === undefined) return;

                    if (rowIndex < currentData.rows.length) {
                        const oldRow = currentData.rows[rowIndex];
                        const identifier = getRowIdentifier(oldRow, cols, schema);
                        Object.keys(newRow).forEach((col) => {
                            const colIdx = cols.indexOf(col);
                            if (colIdx === -1) return;
                            const oldVal = oldRow[colIdx];
                            const newVal = newRow[col];

                            if (String(oldVal) !== String(newVal)) {
                                newChanges.push({
                                    type: 'UPDATE',
                                    tableName: activeTab.title,
                                    rowIndex: rowIndex,
                                    rowData: oldRow,
                                    column: col,
                                    oldValue: oldVal,
                                    newValue: newVal,
                                    generatedSql: `UPDATE ${activeTab.title} SET ${col} = ? WHERE …`,
                                    identifier,
                                    updates: [{ column: col, value: newVal === 'NULL' ? null : newVal }],
                                });
                            }
                        });
                    }
                });

                if (newChanges.length > 0) {
                    setPendingChanges((prev) => {
                        const current = prev[activeTab.id] || [];
                        const filtered = current.filter(
                            (c) =>
                                !(
                                    c.type === 'UPDATE' &&
                                    newChanges.some((nc) => nc.rowIndex === c.rowIndex && nc.column === c.column)
                                )
                        );
                        return { ...prev, [activeTab.id]: [...filtered, ...newChanges] };
                    });
                }

                setShowEditWindow(false);
                return;
            }

            const connectionString = await getConnectionString();
            const tableName = activeTab.title;
            const allKeys = Array.from(new Set(data.flatMap((d) => Object.keys(d))));
            const validKeys = allKeys.filter((k) => k && k !== '');
            if (validKeys.length === 0) return;
            const changes: BatchChange[] = data.map((row) => ({
                operation: 'INSERT',
                table_name: tableName,
                insert_values: Object.fromEntries(
                    validKeys.map((key) => {
                        const value = row[key];
                        return [key, value === undefined || value === '' || value === 'NULL' ? null : value];
                    })
                ),
            }));

            try {
                const affected = await api.applyBatchChanges(connectionString, changes);
                setShowEditWindow(false);
                await fetchTableData(activeTab.id, activeTab.title);
                addLog('Parameterized batch insert', 'Success', activeTab.title, undefined, Number(affected));
            } catch (e) {
                void alertDialog({ title: 'Insert failed', message: String(e), danger: true });
                addLog('Parameterized batch insert', 'Error', activeTab.title, String(e));
            }
        },
        [
            activeTab,
            results,
            selectedIndices,
            tableSchemas,
            setPendingChanges,
            setShowEditWindow,
            fetchTableData,
            addLog,
            getConnectionString,
        ]
    );

    return {
        handlePanelSubmit,
    };
};
