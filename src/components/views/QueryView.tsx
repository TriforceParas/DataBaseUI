import React from 'react';
import { QueryEditor } from '../editors/QueryEditor';
import { ResultsPane } from '../layout';
import {
    type Connection,
    type Tab,
    type TableDataState,
    type PendingChange,
    type PaginationState,
} from '../../types/index';

interface QueryViewProps {
    activeTab: Tab;
    tabQuery: string;
    onQueryChange: (val: string) => void;
    onRunQuery: (query: string, budgetOverrideConfirmation?: string) => void;
    connection: Connection;
    selectedIndices: Set<number>;
    setSelectedIndices: (indices: Set<number> | ((prev: Set<number>) => Set<number>)) => void;
    onCopy: (format: 'CSV' | 'JSON') => void;
    onExport: (format: 'CSV' | 'JSON') => void;
    theme: string;
    tables: string[];
    onSaveQuery: () => void;
    onSaveFunction: () => void;
    onExportSql: () => void;
    isSaved: boolean;
    onSaveChanges?: () => void;

    // ResultsPane props
    results: Record<string, TableDataState>;
    resultsVisible: boolean;
    resultsHeight: number;
    isResizing: boolean;
    paginationMap: Record<string, PaginationState>;
    toggleResults: () => void;
    startResizing: (e: React.MouseEvent) => void;
    onRefresh: () => void;
    onPageChange: (p: number) => void;
    onPageSizeChange: (s: number) => void;
    onSort: (col: string) => void;
    activeDropdown: 'copy' | 'export' | 'pageSize' | null;
    setActiveDropdown: (d: 'copy' | 'export' | 'pageSize' | null) => void;
    onUpdateValue: (rowIdx: number, col: string, val: string | null) => void;
    pendingChanges: Record<string, PendingChange[]>;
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
    onSaveFunction,
    onExportSql,
    isSaved,
    onSaveChanges,
    results,
    resultsVisible,
    resultsHeight,
    isResizing,
    paginationMap,
    toggleResults,
    startResizing,
    onRefresh,
    onPageChange,
    onPageSizeChange,
    onSort,
    activeDropdown,
    setActiveDropdown,
    onUpdateValue,
    pendingChanges,
}) => {
    return (
        <div style={{ display: 'flex', flexDirection: 'column', height: '100%' }}>
            <div
                style={{
                    minHeight: 30,
                    padding: '5px 10px',
                    borderBottom: '1px solid var(--border-color)',
                    display: 'flex',
                    alignItems: 'center',
                    gap: 12,
                    color: 'var(--text-secondary)',
                    fontSize: '0.72rem',
                    background: 'var(--bg-secondary)',
                }}
            >
                <strong style={{ color: 'var(--text-primary)' }}>Per-run budget</strong>
                <span>{connection.query_timeout_seconds}s</span>
                <span>{connection.query_row_limit.toLocaleString()} rows</span>
                <span>{(connection.query_result_limit_bytes / (1024 * 1024)).toFixed(0)} MiB</span>
                <button
                    type="button"
                    style={{
                        marginLeft: 'auto',
                        border: '1px solid #d97706',
                        borderRadius: 5,
                        background: 'transparent',
                        color: '#d97706',
                        padding: '3px 8px',
                        cursor: 'pointer',
                        fontSize: '0.7rem',
                    }}
                    title="Run once with a 15-minute, 100,000-row, 100 MiB hard safety ceiling"
                    onClick={() => {
                        const confirmation = window.prompt(
                            'This run can consume significantly more time and memory. Type RUN WITH RELAXED LIMITS to continue:'
                        );
                        if (confirmation === 'RUN WITH RELAXED LIMITS') onRunQuery(tabQuery, confirmation);
                    }}
                >
                    Relax limits once…
                </button>
            </div>
            {/* Query Toolbar */}
            <div style={{ flex: 1, minHeight: 0, overflow: 'hidden' }}>
                <QueryEditor
                    value={tabQuery}
                    onChange={onQueryChange}
                    onRunQuery={onRunQuery}
                    selectedRowCount={selectedIndices.size}
                    onCopy={() => onCopy('CSV')}
                    onExport={onExport}
                    theme={theme}
                    tables={tables}
                    onSaveQuery={onSaveQuery}
                    onSaveFunction={onSaveFunction}
                    onExportSql={onExportSql}
                    isSaved={isSaved}
                    onSaveChanges={onSaveChanges}
                />
            </div>

            <ResultsPane
                activeTabId={activeTab.id}
                activeTabType={activeTab.type}
                results={results}
                resultsVisible={resultsVisible}
                resultsHeight={resultsHeight}
                isResizing={isResizing}
                paginationMap={paginationMap}
                toggleResults={toggleResults}
                startResizing={startResizing}
                onRefresh={onRefresh}
                onPageChange={onPageChange}
                onPageSizeChange={onPageSizeChange}
                onSort={onSort}
                selectedIndices={selectedIndices}
                setSelectedIndices={setSelectedIndices}
                activeDropdown={activeDropdown}
                setActiveDropdown={setActiveDropdown}
                onUpdateValue={onUpdateValue}
                pendingChanges={pendingChanges}
                onExport={onExport}
                onCopy={onCopy}
            />
        </div>
    );
};
