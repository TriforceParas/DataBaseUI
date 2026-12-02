/**
 * Table Operations Hook
 *
 * Handles destructive table operations: truncate, drop, and duplicate.
 * Manages confirmation modals for safety on destructive actions.
 */

import { useState, useCallback } from 'react';
import { alertDialog } from '../components/common/dialogService';
import { type Connection } from '../types/index';
import * as api from '../api';

interface UseTableOperationsProps {
    connection: Connection;
    onRefreshTables: () => void;
    onTableDropped: (tableName: string) => void;
    addLog: (
        query: string,
        status: 'Success' | 'Error',
        table?: string,
        error?: string,
        rows?: number,
        user?: string
    ) => void;
}

export const useTableOperations = ({
    connection,
    onRefreshTables,
    onTableDropped,
    addLog,
}: UseTableOperationsProps) => {
    const [tableConfirmModal, setTableConfirmModal] = useState<{
        type: 'truncate' | 'drop';
        tableName: string;
    } | null>(null);

    const [duplicateTableModal, setDuplicateTableModal] = useState<string | null>(null);

    const getConnectionString = useCallback(async (): Promise<string> => {
        return await api.getConnectionString(connection.id, connection.database_name);
    }, [connection.id, connection.database_name]);

    const handleDuplicateTable = (tableName: string) => {
        setDuplicateTableModal(tableName);
    };

    const confirmDuplicateTable = async (newName: string, includeData: boolean) => {
        if (!duplicateTableModal) return;

        try {
            const connectionString = await getConnectionString();
            await api.duplicateTable({
                connectionString,
                sourceTable: duplicateTableModal,
                newTable: newName,
                includeData,
            });
            onRefreshTables();
            addLog(`CREATE TABLE ${newName} LIKE ${duplicateTableModal}`, 'Success', newName, undefined, 0, 'System');
        } catch (e) {
            console.error('Failed to duplicate table:', e);
            void alertDialog({ title: 'Duplicate failed', message: String(e), danger: true });
            addLog(
                `CREATE TABLE ${newName} LIKE ${duplicateTableModal}`,
                'Error',
                duplicateTableModal,
                String(e),
                0,
                'System'
            );
        }
        setDuplicateTableModal(null);
    };

    const handleTruncateTable = (tableName: string) => {
        setTableConfirmModal({ type: 'truncate', tableName });
    };

    const handleDropTable = (tableName: string) => {
        setTableConfirmModal({ type: 'drop', tableName });
    };

    const confirmTableOperation = async () => {
        if (!tableConfirmModal) return;

        try {
            const connectionString = await getConnectionString();
            if (tableConfirmModal.type === 'truncate') {
                await api.truncateTable(connectionString, tableConfirmModal.tableName);
                onRefreshTables();
                addLog(
                    `TRUNCATE TABLE ${tableConfirmModal.tableName}`,
                    'Success',
                    tableConfirmModal.tableName,
                    undefined,
                    0,
                    'System'
                );
            } else if (tableConfirmModal.type === 'drop') {
                await api.dropTable(connectionString, tableConfirmModal.tableName);
                onTableDropped(tableConfirmModal.tableName);
                onRefreshTables();
                addLog(
                    `DROP TABLE ${tableConfirmModal.tableName}`,
                    'Success',
                    tableConfirmModal.tableName,
                    undefined,
                    0,
                    'System'
                );
            }
        } catch (e) {
            console.error(`Failed to ${tableConfirmModal.type} table:`, e);
            void alertDialog({ title: `Could not ${tableConfirmModal.type} table`, message: String(e), danger: true });
            addLog(
                `${tableConfirmModal.type.toUpperCase()} TABLE ${tableConfirmModal.tableName}`,
                'Error',
                tableConfirmModal.tableName,
                String(e),
                0,
                'System'
            );
        }
        setTableConfirmModal(null);
    };

    return {
        tableConfirmModal,
        setTableConfirmModal,
        duplicateTableModal,
        setDuplicateTableModal,
        handleDuplicateTable,
        confirmDuplicateTable,
        handleTruncateTable,
        handleDropTable,
        confirmTableOperation,
    };
};
