import React, { lazy, Suspense } from 'react';
import {
    type Tab,
    type PendingChange,
    type ColumnSchema,
    type SystemLog,
    type PaginationState,
    type TableDataState,
    type Connection,
    type QueryResult,
} from '../../types/index';
import { type TableCreatorState } from '../editors';
import { EmptyStateView } from './EmptyStateView';
import { TableTabView } from './TableTabView';
import { LogTabView } from './LogTabView';
import { emptyFilterGroup } from '../../features/filters/filterModel';
import { type FilterGroup } from '../../types';

const TableCreatorView = lazy(() =>
    import('./TableCreatorView').then((module) => ({ default: module.TableCreatorView }))
);
const SchemaDiagramView = lazy(() =>
    import('./SchemaDiagramView').then((module) => ({ default: module.SchemaDiagramView }))
);
const QueryView = lazy(() => import('./QueryView').then((module) => ({ default: module.QueryView })));

const ViewFallback = () => (
    <div style={{ height: '100%', display: 'grid', placeItems: 'center', color: 'var(--text-secondary)' }}>
        Loading view…
    </div>
);

interface MainViewContentProps {
    activeTab: Tab | undefined;
    activeTabId: string;

    // Common State
    results: Record<string, TableDataState>;
    selectedIndices: Set<number>;
    setSelectedIndices: React.Dispatch<React.SetStateAction<Set<number>>>;
    paginationMap: Record<string, PaginationState>;
    setPaginationMap: React.Dispatch<React.SetStateAction<Record<string, PaginationState>>>;
    pendingChanges: Record<string, PendingChange[]>;
    setPendingChanges: React.Dispatch<React.SetStateAction<Record<string, PendingChange[]>>>;
    highlightRowIndex: number | null;
    tableSchemas: Record<string, ColumnSchema[]>;
    logs: SystemLog[];
    clearLogs: () => Promise<void>;
    refreshLogs: () => Promise<void>;
    tables: string[];
    theme: string;

    // TableCreator State
    tableCreatorStates: Record<string, TableCreatorState>;
    originalSchemas: Record<string, TableCreatorState>;
    setTableCreatorStates: React.Dispatch<React.SetStateAction<Record<string, TableCreatorState>>>;
    connection: Connection;

    // Query State
    tabQueries: Record<string, string>;
    setTabQueries: React.Dispatch<React.SetStateAction<Record<string, string>>>;
    resultsVisible: boolean;
    resultsHeight: number;
    isResizing: boolean;
    toggleResults: () => void;
    startResizing: (e: React.MouseEvent) => void;

    // All Handlers
    onInsertRow: () => void;
    onDeleteRows: () => void;
    onCopy: (format: 'CSV' | 'JSON', source?: QueryResult) => void;
    onExport: (format: 'CSV' | 'JSON', source?: QueryResult) => void;
    fetchTableData: (
        tabId: string,
        tableName: string,
        page?: number,
        pageSize?: number,
        filtersOverride?: FilterGroup
    ) => void;
    setSortState: React.Dispatch<React.SetStateAction<{ column: string; direction: 'ASC' | 'DESC' } | null>>;
    onCellEdit: (rowIndex: number, column: string, newValue: string | null) => void;
    onRowDelete: (rowIndex: number) => void;
    onRunQuery: (query: string, budgetOverrideConfirmation?: string) => void;
    onTableClick: (tableName: string) => void;
    onTableCreated: () => void;
    setShowChangelog: React.Dispatch<React.SetStateAction<boolean>>;
    handleAddQuery: () => void;
    handleSaveQuery: () => void;
    handleUpdateQuery: ((id: number, name: string, sql: string) => void) | undefined;
    handleExportQuery: () => void;
    handleSort: (column: string) => void;
    setIsCapturing: React.Dispatch<React.SetStateAction<boolean>>;
    addToast: (title: string, message: string, filePath?: string, type?: 'success' | 'error' | 'info') => void;

    // Filter props
    filtersMap: Record<string, FilterGroup>;
    updateFilters: (tabId: string, tableName: string, filters: FilterGroup) => void;
}

export const MainViewContent: React.FC<MainViewContentProps> = ({
    activeTab,
    activeTabId,
    results,
    selectedIndices,
    setSelectedIndices,
    paginationMap,
    setPaginationMap,
    pendingChanges,
    setPendingChanges,
    highlightRowIndex,
    tableSchemas,
    logs,
    clearLogs,
    refreshLogs,
    tables,
    theme,
    tableCreatorStates,
    originalSchemas,
    setTableCreatorStates,
    connection,
    tabQueries,
    setTabQueries,
    resultsVisible,
    resultsHeight,
    isResizing,
    toggleResults,
    startResizing,
    onInsertRow,
    onDeleteRows,
    onCopy,
    onExport,
    fetchTableData,
    setSortState,
    onCellEdit,
    onRowDelete,
    onRunQuery,
    onTableClick,
    onTableCreated,
    setShowChangelog,
    handleAddQuery,
    handleSaveQuery,
    handleUpdateQuery,
    handleExportQuery,
    handleSort,
    setIsCapturing,
    addToast,
    filtersMap,
    updateFilters,
}) => {
    if (!activeTab) {
        return <EmptyStateView onOpenNewQuery={handleAddQuery} />;
    }

    if (activeTab.type === 'table') {
        return (
            <TableTabView
                activeTab={activeTab}
                results={results}
                selectedIndices={selectedIndices}
                setSelectedIndices={setSelectedIndices}
                paginationMap={paginationMap}
                pendingChanges={pendingChanges}
                highlightRowIndex={highlightRowIndex}
                tableSchemas={tableSchemas}
                filters={filtersMap[activeTab.id] || emptyFilterGroup()}
                dbType={connection.db_type}
                rowLimit={connection.query_row_limit}
                onFiltersChange={(filters) => {
                    updateFilters(activeTab.id, activeTab.title, filters);
                    // Refetch data when filters change - pass filters directly to avoid stale state
                    fetchTableData(activeTab.id, activeTab.title, 1, undefined, filters);
                }}
                onInsertRow={onInsertRow}
                onRefresh={() => fetchTableData(activeTab.id, activeTab.title)}
                onDeleteRows={onDeleteRows}
                onCopy={onCopy}
                onExport={onExport}
                onPageChange={(p) => fetchTableData(activeTab.id, activeTab.title, p)}
                onPageSizeChange={(s) => fetchTableData(activeTab.id, activeTab.title, 1, s)}
                onSort={(col) =>
                    setSortState((prev) =>
                        prev?.column === col && prev.direction === 'ASC'
                            ? { column: col, direction: 'DESC' }
                            : { column: col, direction: 'ASC' }
                    )
                }
                onCellEdit={onCellEdit}
                onRowDelete={onRowDelete}
                onRecoverRow={(rowIndex) => {
                    setPendingChanges((prev) => ({
                        ...prev,
                        [activeTab.id]: (prev[activeTab.id] || []).filter(
                            (c) => !(c.type === 'DELETE' && c.rowIndex === rowIndex)
                        ),
                    }));
                }}
            />
        );
    }

    if (activeTab.type === 'logs') {
        return (
            <LogTabView
                activeTab={activeTab}
                logs={logs}
                paginationMap={paginationMap}
                setPaginationMap={setPaginationMap}
                onCopy={onCopy}
                onExport={onExport}
                onClear={clearLogs}
                onRefresh={refreshLogs}
            />
        );
    }

    if (activeTab.type === 'create-table') {
        return (
            <Suspense fallback={<ViewFallback />}>
                <TableCreatorView
                    activeTabId={activeTab.id}
                    activeTabTitle={activeTab.title}
                    connection={connection}
                    tableCreatorStates={tableCreatorStates}
                    originalSchemas={originalSchemas}
                    setTableCreatorStates={setTableCreatorStates}
                    onSuccess={onTableCreated}
                    setPendingChanges={setPendingChanges}
                    setShowChangelog={setShowChangelog}
                />
            </Suspense>
        );
    }

    if (activeTab.type === 'schema-diagram') {
        return (
            <Suspense fallback={<ViewFallback />}>
                <SchemaDiagramView
                    tables={tables}
                    tableSchemas={tableSchemas}
                    onTableClick={onTableClick}
                    theme={theme}
                    setIsCapturing={setIsCapturing}
                    addToast={addToast}
                />
            </Suspense>
        );
    }

    // Default: Query View
    return (
        <Suspense fallback={<ViewFallback />}>
            <QueryView
                activeTab={activeTab}
                tabQuery={tabQueries[activeTabId] || ''}
                onQueryChange={(val) => setTabQueries((prev) => ({ ...prev, [activeTabId]: val }))}
                onRunQuery={onRunQuery}
                connection={connection}
                selectedIndices={selectedIndices}
                setSelectedIndices={setSelectedIndices}
                onCopy={onCopy}
                onExport={onExport}
                theme={theme}
                tables={tables}
                onSaveQuery={handleSaveQuery}
                onExportSql={handleExportQuery}
                isSaved={!!activeTab.savedQueryId}
                onSaveChanges={() => {
                    if (activeTab.savedQueryId && handleUpdateQuery) {
                        handleUpdateQuery(activeTab.savedQueryId, activeTab.title, tabQueries[activeTabId] || '');
                    }
                }}
                results={results}
                resultsVisible={resultsVisible}
                resultsHeight={resultsHeight}
                isResizing={isResizing}
                toggleResults={toggleResults}
                startResizing={startResizing}
                onSort={handleSort}
            />
        </Suspense>
    );
};
