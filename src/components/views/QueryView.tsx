import React, { useCallback, useEffect, useRef, useState } from 'react';
import * as api from '../../api';
import { useConnectionWorkspace, useWorkspaceData } from '../../features/workspace/WorkspaceContext';
import { QueryEditor } from '../editors/QueryEditor';
import { QueryResults } from '../layout/QueryResults';
import { RelaxedLimitsModal } from '../modals';
import { type Connection, type Tab, type TableDataState, type QueryResult } from '../../types/index';

interface QueryViewProps {
    activeTab: Tab;
    tabQuery: string;
    onQueryChange: (val: string) => void;
    onRunQuery: (query: string, budgetOverrideConfirmation?: string) => void;
    connection: Connection;
    selectedIndices: Set<number>;
    setSelectedIndices: (indices: Set<number> | ((prev: Set<number>) => Set<number>)) => void;
    onCopy: (format: 'CSV' | 'JSON', source?: QueryResult) => void;
    onExport: (format: 'CSV' | 'JSON', source?: QueryResult) => void;
    theme: string;
    tables: string[];
    onSaveQuery: () => void;
    onExportSql: () => void;
    isSaved: boolean;
    onSaveChanges?: () => void;

    // Results panel
    results: Record<string, TableDataState>;
    resultsVisible: boolean;
    resultsHeight: number;
    isResizing: boolean;
    toggleResults: () => void;
    startResizing: (e: React.MouseEvent) => void;
    onSort: (col: string) => void;
}

export const QueryView: React.FC<QueryViewProps> = ({
    activeTab,
    tabQuery,
    onQueryChange,
    onRunQuery,
    connection,
    selectedIndices,
    setSelectedIndices,
    onCopy,
    onExport,
    theme,
    tables,
    onSaveQuery,
    onExportSql,
    isSaved,
    onSaveChanges,
    results,
    resultsVisible,
    resultsHeight,
    isResizing,
    toggleResults,
    startResizing,
    onSort,
}) => {
    const [showRelaxedLimitsModal, setShowRelaxedLimitsModal] = useState(false);
    const { sessionId, currentDbName } = useConnectionWorkspace();
    const { tableSchemas } = useWorkspaceData();

    // Column names for autocomplete: reuse schemas the workspace already loaded, fetch the rest once.
    const columnCache = useRef(new Map<string, Promise<string[]>>());
    useEffect(() => columnCache.current.clear(), [sessionId]);
    const getColumns = useCallback(
        (table: string) => {
            const known = tableSchemas[table];
            if (known) return Promise.resolve(known.map((column) => column.name));
            let pending = columnCache.current.get(table);
            if (!pending && sessionId) {
                pending = api
                    .getTableSchema(sessionId, table)
                    .then((schema) => schema.map((column) => column.name))
                    .catch(() => {
                        columnCache.current.delete(table);
                        return [];
                    });
                columnCache.current.set(table, pending);
            }
            return pending ?? Promise.resolve([]);
        },
        [sessionId, tableSchemas]
    );

    const runWithRelaxedLimits = () => {
        setShowRelaxedLimitsModal(false);
        onRunQuery(tabQuery, 'RUN WITH RELAXED LIMITS');
    };

    return (
        <div style={{ display: 'flex', flexDirection: 'column', height: '100%' }}>
            <div style={{ flex: 1, minHeight: 0, overflow: 'hidden' }}>
                <QueryEditor
                    value={tabQuery}
                    onChange={onQueryChange}
                    onRunQuery={onRunQuery}
                    theme={theme}
                    tables={tables}
                    dbType={connection.db_type}
                    connectionName={connection.name}
                    databaseName={currentDbName ?? connection.database_name}
                    getColumns={getColumns}
                    isRunning={!!results[activeTab.id]?.loading}
                    budget={{
                        timeoutSeconds: connection.query_timeout_seconds,
                        rowLimit: connection.query_row_limit,
                        resultLimitBytes: connection.query_result_limit_bytes,
                    }}
                    onRelaxLimits={() => setShowRelaxedLimitsModal(true)}
                    onSaveQuery={onSaveQuery}
                    onExportSql={onExportSql}
                    isSaved={isSaved}
                    onSaveChanges={onSaveChanges}
                />
            </div>

            <QueryResults
                result={results[activeTab.id]}
                visible={resultsVisible}
                height={resultsHeight}
                isResizing={isResizing}
                onToggle={toggleResults}
                onStartResize={startResizing}
                onSort={onSort}
                selectedIndices={selectedIndices}
                setSelectedIndices={setSelectedIndices}
                onExport={onExport}
                onCopy={onCopy}
            />

            {showRelaxedLimitsModal && (
                <RelaxedLimitsModal
                    onConfirm={runWithRelaxedLimits}
                    onCancel={() => setShowRelaxedLimitsModal(false)}
                />
            )}
        </div>
    );
};
