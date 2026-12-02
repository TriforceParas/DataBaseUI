import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { confirmDialog } from './common/dialogService';
import * as api from '../api';

import { type Connection, type ColumnSchema, type SavedQuery } from '../types/index';
import { MainLayout } from './layout/MainLayout';
import { type TableCreatorState } from './editors';
import { openConnectionWindow } from '../utils/windowManager';
import {
    useSystemLogs,
    useSavedItems,
    useTableOperations,
    useTableData,
    useResultsPane,
    useTabs,
    useTableActions,
    usePersistenceActions,
    useDatabaseRegistry,
    useChangeManager,
    useAppSystem,
    useSchemaOperations,
    useDataMutation,
    type ChangeError,
    useSession,
    useToast,
    useRememberedTabs,
} from '../hooks';
import { ErrorSummaryModal } from './modals/ErrorSummaryModal';
import { WorkspaceProviders, type WorkspaceContextValue } from '../features/workspace/WorkspaceContext';
import { supportsEngineCapability, type EngineCapability } from '../features/connections/engineCapabilities';

interface MainInterfaceProps {
    connection: Connection;
    onSwitchConnection: (conn: Connection) => void;
}

export const MainInterface: React.FC<MainInterfaceProps> = ({ connection: initialConnection, onSwitchConnection }) => {
    const [connection, setConnection] = useState<Connection>(initialConnection);

    useEffect(() => {
        setConnection(initialConnection);
    }, [initialConnection]);

    const { sessionId, health: connectionHealth, isReconnecting } = useSession(connection);

    const {
        sidebarOpen,
        setSidebarOpen,
        theme,
        setTheme,
        zoom,
        setZoom,
        showDbMenu,
        setShowDbMenu,
        isCapturing,
        setIsCapturing,
        availableThemes,
        enableChangeLog,
        setEnableChangeLog,
        defaultExportPath,
        setDefaultExportPath,
    } = useAppSystem();

    // --- Modal State ---
    const [showPreferences, setShowPreferences] = useState(false);
    const [tableSchemas, setTableSchemas] = useState<Record<string, ColumnSchema[]>>({});
    const [showEditWindow, setShowEditWindow] = useState(false);

    const { toasts, addToast, dismissToast } = useToast();
    const guardWrite = <T extends (...args: never[]) => unknown>(
        action: T,
        capability: Extract<EngineCapability, 'gridWrite' | 'schemaWrite'> = 'gridWrite'
    ): T => {
        if (!connection.read_only && supportsEngineCapability(connection.db_type, capability)) {
            return action;
        }
        return ((..._args: Parameters<T>) => {
            const isReadOnly = connection.read_only;
            addToast(
                isReadOnly ? 'Read-only connection' : 'Action unavailable',
                isReadOnly
                    ? 'DB+ blocked this write before it reached the database.'
                    : `${capability === 'schemaWrite' ? 'Schema changes' : 'Grid editing'} are not yet supported for this database engine. You can still browse data and use the SQL editor.`,
                undefined,
                'info'
            );
        }) as T;
    };

    const registry = useDatabaseRegistry(connection, sessionId);
    const { tables, savedConnections, tags, tableTags, refreshTrigger, fetchTables } = registry;

    const { logs, addLog, clearLogs, refreshLogs } = useSystemLogs();

    const {
        tabs,
        setTabs,
        activeTabId,
        setActiveTabId,
        tabQueries,
        setTabQueries,
        activeTab,
        handleAddTableTab,
        handleAddQuery,
        closeTab: closeTabState,
        handleDragEnd,
        handleOpenSavedQuery,
    } = useTabs();

    const currentDbName = connection.database_name || connection.name;

    const {
        results,
        setResults,
        paginationMap,
        setPaginationMap,
        sortState,
        setSortState,
        handleSort,
        fetchTableData,
        handleRunQuery: runQuery,
        filtersMap,
        setFiltersMap,
        updateFilters,
    } = useTableData({ connection, sessionId, addLog, tableSchemas, setTableSchemas });

    const { resultsHeight, isResizing, resultsVisible, toggleResults, startResizing } = useResultsPane();

    const [selectedIndicesMap, setSelectedIndicesMap] = useState<Record<string, Set<number>>>({});
    const selectedIndices = useMemo(
        () => selectedIndicesMap[activeTabId] || new Set<number>(),
        [activeTabId, selectedIndicesMap]
    );

    // Auto-pin tab when user interacts with it
    const pinActiveTab = useCallback(() => {
        setTabs((prevTabs) =>
            prevTabs.map((t) => (t.id === activeTabId && t.isPreview ? { ...t, isPreview: false } : t))
        );
    }, [activeTabId, setTabs]);

    const setSelectedIndices = useCallback(
        (action: Set<number> | ((prev: Set<number>) => Set<number>)) => {
            // Pin tab when user selects rows (indicates interaction)
            pinActiveTab();
            setSelectedIndicesMap((prev) => {
                const current = prev[activeTabId] || new Set();
                const next = typeof action === 'function' ? action(current) : action;
                return { ...prev, [activeTabId]: next };
            });
        },
        [activeTabId, pinActiveTab]
    );

    // Insert/Edit Panel State
    const [panelColumns, setPanelColumns] = useState<string[]>([]);
    // Dropdown state for Table View

    const { savedQueries, saveQuery, deleteQuery, updateQuery } = useSavedItems(connection);

    // Reopen the tabs from last time when the welcome screen's "Continue" asked for it.
    useRememberedTabs({
        connectionId: connection.id,
        currentDbName,
        tabs,
        setTabs,
        setActiveTabId,
        savedQueries,
        openSavedQuery: handleOpenSavedQuery,
    });
    const [saveModal, setSaveModal] = useState<{ type: 'query' } | null>(null);

    const {
        tableConfirmModal,
        setTableConfirmModal,
        duplicateTableModal,
        setDuplicateTableModal,
        handleDuplicateTable,
        confirmDuplicateTable,
        handleTruncateTable,
        handleDropTable,
        confirmTableOperation,
    } = useTableOperations({
        connection,
        onRefreshTables: fetchTables,
        onTableDropped: (tableName) => {
            setTabs(tabs.filter((t) => !(t.title === tableName && t.databaseName === currentDbName)));
        },
        addLog,
    });

    const [tableCreatorStates, setTableCreatorStates] = useState<Record<string, TableCreatorState>>({});
    const [originalSchemas, setOriginalSchemas] = useState<Record<string, TableCreatorState>>({});

    const tableCreatorStatesRef = React.useRef(tableCreatorStates);
    React.useEffect(() => {
        tableCreatorStatesRef.current = tableCreatorStates;
    }, [tableCreatorStates]);

    const [changeErrors, setChangeErrors] = useState<ChangeError[]>([]);
    const [showErrorModal, setShowErrorModal] = useState(false);

    const refreshEditTableSchemaRef = React.useRef<((tabId: string, tableName: string) => Promise<void>) | null>(null);

    const handleChangeManagerSuccess = React.useCallback(() => {
        fetchTables();

        const tabsRef = tabs;
        Object.keys(tableCreatorStatesRef.current).forEach((tabId) => {
            const state = tableCreatorStatesRef.current[tabId];
            if (state && refreshEditTableSchemaRef.current) {
                const tab = tabsRef.find((t) => t.id === tabId);
                if (tab && tab.title.startsWith('Edit:')) {
                    refreshEditTableSchemaRef.current(tabId, state.tableName);
                }
            }
        });
    }, [fetchTables, tabs]);

    // Handle errors from change confirmation
    const handleChangeErrors = React.useCallback((errors: ChangeError[]) => {
        setChangeErrors(errors);
        setShowErrorModal(true);
    }, []);

    const changeManager = useChangeManager(connection, {
        onSuccess: handleChangeManagerSuccess,
        onErrors: handleChangeErrors,
        sessionId,
    });
    const {
        pendingChanges,
        setPendingChanges,
        showChangelog,
        setShowChangelog,
        highlightRowIndex,
        flashRow,
        handleRevertChange,
        handleConfirmChanges,
        handleDiscardChanges,
        executeConfirmChanges,
        executeConfirmSelected,
        executeDiscardChanges,
        executeDiscardSelected,
        retryWithFKDisabled,
        activeChangeOperationId,
        cancelActiveChangeOperation,
    } = changeManager;

    /** Asks before throwing away staged grid changes; resolves true when there are none. */
    const confirmDiscardChanges = async (message: string) =>
        !Object.values(pendingChanges).some((list) => list.length > 0) ||
        confirmDialog({ title: 'Discard unsaved changes?', message, confirmLabel: 'Discard and switch', danger: true });

    /** Clears every per-database piece of workspace state (tabs, results, staged changes, …). */
    const resetWorkspace = () => {
        setTabs([]);
        setActiveTabId('');
        setTabQueries({});
        setPendingChanges({});
        setResults({});
        setSelectedIndicesMap({});
        setPaginationMap({});
        setFiltersMap({});
        setTableSchemas({});
        setTableCreatorStates({});
        setOriginalSchemas({});
        setShowEditWindow(false);
    };

    const handleSwitchDatabase = async (dbName: string) => {
        if (
            !(await confirmDiscardChanges(
                'You have staged changes in the current database. Switching databases will discard them.'
            ))
        ) {
            return;
        }
        setConnection({ ...connection, database_name: dbName });
        resetWorkspace();
    };

    // Wrapper to execute confirm with the required arguments
    const handleExecuteConfirm = React.useCallback(() => {
        executeConfirmChanges(tabs, results, addLog, fetchTableData);
    }, [executeConfirmChanges, tabs, results, addLog, fetchTableData]);

    // Wrapper to execute discard with the required arguments
    const handleExecuteDiscard = React.useCallback(() => {
        // Capture tabs with changes before they are cleared
        const tabsToRefresh = Object.keys(pendingChanges);

        executeDiscardChanges(setSelectedIndices);

        // Refresh data for all tabs that had changes
        tabsToRefresh.forEach((tabId) => {
            const tab = tabs.find((t) => t.id === tabId);
            if (tab && tab.type === 'table') {
                fetchTableData(tabId, tab.title);
            }
        });
    }, [executeDiscardChanges, setSelectedIndices, pendingChanges, tabs, fetchTableData]);

    // Wrapper for selective confirm
    const handleConfirmSelected = React.useCallback(
        (selected: { tabId: string; indices: number[] }[]) => {
            executeConfirmSelected(selected, tabs, results, addLog, fetchTableData);
        },
        [executeConfirmSelected, tabs, results, addLog, fetchTableData]
    );

    // Wrapper for selective discard
    const handleDiscardSelected = React.useCallback(
        (selected: { tabId: string; indices: number[] }[]) => {
            executeDiscardSelected(selected);

            // Refresh data for affected tabs
            const uniqueTabs = new Set(selected.map((s) => s.tabId));
            uniqueTabs.forEach((tabId) => {
                const tab = tabs.find((t) => t.id === tabId);
                if (tab && tab.type === 'table') {
                    fetchTableData(tabId, tab.title);
                }
            });
        },
        [executeDiscardSelected, tabs, fetchTableData]
    );

    // Wrapper for revert change (single)
    const handleRevertChangeWrapper = React.useCallback(
        (tabId: string, index: number) => {
            handleRevertChange(tabId, index);
            const tab = tabs.find((t) => t.id === tabId);
            if (tab && tab.type === 'table') {
                fetchTableData(tabId, tab.title);
            }
        },
        [handleRevertChange, tabs, fetchTableData]
    );

    const { handleInsertRow, handleCellEdit, handleRowDelete, handleDeleteRows } = useTableActions({
        activeTab,
        results,
        pendingChanges,
        setPendingChanges,
        selectedIndices,
        setSelectedIndices,
        connection,
        sessionId,
        enableChangeLog,
        addLog,
        fetchTableData,
        tableSchemas,
    });

    const { handleSaveQuery, handleUpdateQuery, handleCopy, handleExport, handleExportQueryToFile } =
        usePersistenceActions({
            activeTab,
            tabQueries,
            results,
            saveQuery,
            updateQuery,
            setTabs,
            addToast,
            logs,
            selectedIndices,
            defaultExportPath,
        });

    const handleDeleteQuery = deleteQuery;
    // Run a saved query straight from the sidebar: open (or focus) its tab, then run what that
    // tab's editor holds so the results always match the SQL on screen.
    const handleRunSavedQuery = (query: SavedQuery) => {
        const tabId = handleOpenSavedQuery(query);
        const sql = tabQueries[tabId] ?? query.query;
        if (sql.trim()) void runQuery(tabId, sql);
    };

    // Reset view state on tab switch
    useEffect(() => {
        setSelectedIndicesMap((prev) => ({ ...prev, [activeTabId]: new Set() }));
        setSortState(null);
        setShowEditWindow(false);
    }, [activeTabId, setSortState]);

    // Fetch data when switching to a table tab if not already loaded
    useEffect(() => {
        if (activeTab && activeTab.type === 'table') {
            if (!results[activeTab.id]) {
                fetchTableData(activeTab.id, activeTab.title);
            }
        }
    }, [activeTab, fetchTableData, results]);

    // Re-fetch when sort changes
    useEffect(() => {
        if (activeTab && activeTab.type === 'table') {
            fetchTableData(activeTab.id, activeTab.title);
        }
    }, [activeTab, fetchTableData, sortState]);

    const handleRefresh = () => {
        if (!activeTab) return;
        if (activeTab.type === 'table') {
            fetchTableData(activeTab.id, activeTab.title);
        } else if (activeTab.type === 'query') {
            const query = tabQueries[activeTab.id];
            if (query && query.trim()) runQuery(activeTab.id, query);
        }
    };

    // Single click opens a replaceable preview; double-clicking the sidebar item or tab pins it.
    const handleTableClick = (tableName: string) => {
        // Check if already exists as a pinned tab for THIS database
        const existingPinned = tabs.find(
            (t) => t.title === tableName && t.type === 'table' && !t.isPreview && t.databaseName === currentDbName
        );
        if (existingPinned) {
            setActiveTabId(existingPinned.id);
            return;
        }

        // Check if this table is already the preview tab for THIS database
        const existingPreview = tabs.find(
            (t) => t.title === tableName && t.type === 'table' && t.isPreview && t.databaseName === currentDbName
        );
        if (existingPreview) {
            setActiveTabId(existingPreview.id);
            return;
        }

        // Find any existing preview tab (to replace it)
        const previewTab = tabs.find((t) => t.isPreview);

        const newTabId = `table-${currentDbName}-${tableName}`;

        if (previewTab) {
            // Replace the preview tab with the new table
            setTabs(
                tabs.map((t) =>
                    t.id === previewTab.id
                        ? { ...t, id: newTabId, title: tableName, isPreview: true, databaseName: currentDbName }
                        : t
                )
            );
            // Clear results for old preview tab if it's different
            if (previewTab.id !== newTabId) {
                const newResults = { ...results };
                delete newResults[previewTab.id];
                setResults(newResults);
            }
            setActiveTabId(newTabId);
        } else {
            // Create new preview tab
            setTabs([
                ...tabs,
                { id: newTabId, type: 'table', title: tableName, isPreview: true, databaseName: currentDbName },
            ]);
            setActiveTabId(newTabId);
        }
    };

    // Pin tab (remove preview mode) - called on double-click
    const pinTab = (tabId: string) => {
        setTabs((currentTabs) => currentTabs.map((t) => (t.id === tabId ? { ...t, isPreview: false } : t)));
    };

    const handleTableDoubleClick = (tableName: string) => {
        const tabId = `table-${currentDbName}-${tableName}`;

        setTabs((currentTabs) => {
            const existingTableTab = currentTabs.find(
                (tab) => tab.type === 'table' && tab.title === tableName && tab.databaseName === currentDbName
            );

            if (existingTableTab) {
                return currentTabs.map((tab) => (tab.id === existingTableTab.id ? { ...tab, isPreview: false } : tab));
            }

            return [
                ...currentTabs,
                { id: tabId, type: 'table', title: tableName, isPreview: false, databaseName: currentDbName },
            ];
        });
        setActiveTabId(tabId);
    };

    const { handleGetTableSchema, handleEditTableSchema, refreshEditTableSchema } = useSchemaOperations({
        connection,
        sessionId,
        tabs,
        setTabs,
        setActiveTabId,
        setResults,
        setTableCreatorStates,
        setOriginalSchemas,
        addLog,
    });

    // Update ref with actual function (avoids circular dependency)
    React.useEffect(() => {
        refreshEditTableSchemaRef.current = refreshEditTableSchema;
    }, [refreshEditTableSchema]);

    const closeTab = (e: React.MouseEvent, id: string) => {
        closeTabState(e, id); // Call hook's close logic

        // Clean up results
        setResults((prev) => {
            const newResults = { ...prev };
            delete newResults[id];
            return newResults;
        });
    };

    const handleTableCreated = () => {
        fetchTables();
        if (activeTabId) {
            closeTab({ stopPropagation: () => {} } as React.MouseEvent, activeTabId);
        }
    };

    const handleOpenInsertSidebar = () => {
        // Toggle: if already open, just close it
        if (showEditWindow) {
            setShowEditWindow(false);
            return;
        }

        // Close changelog if open, then open edit pane
        setShowChangelog(false);

        // Check if we have an active table tab
        if (!activeTab || activeTab.type !== 'table') {
            // Still allow opening the pane, but with no data
            setPanelColumns([]);
            setShowEditWindow(true);
            return;
        }

        const currentData = results[activeTab.id]?.data;
        setPanelColumns(currentData?.columns || []);

        setShowEditWindow(true);
    };

    const { handlePanelSubmit } = useDataMutation({
        activeTab,
        results,
        selectedIndices,
        connection,
        tableSchemas,
        setPendingChanges,
        setShowEditWindow,
        fetchTableData,
        addLog,
    });

    // handleNavigateToChange wrapper (needs handleTableClick which is local)
    const handleNavigateToChangeWrapper = (tabId: string, rowIndex: number) => {
        const existingTab = tabs.find((t) => t.id === tabId);
        if (existingTab) {
            setActiveTabId(tabId);
        } else {
            const changes = pendingChanges[tabId];
            if (changes && changes.length > 0) {
                const tableName = changes[0].tableName;
                if (tableName) handleTableClick(tableName);
            }
        }
        flashRow(rowIndex);
    };

    const handleSwitchConnectionWrapper = async (conn: Connection) => {
        if (!(await confirmDiscardChanges('You have staged changes that will be lost if you switch connections.'))) {
            return;
        }
        onSwitchConnection(conn);
        // Clean up even if we expect a remount.
        resetWorkspace();
    };

    const handleExportQuery = handleExportQueryToFile;

    const handleOpenLogs = () => {
        const logTabId = 'system-logs';
        const existing = tabs.find((t) => t.id === logTabId);
        if (!existing) {
            setTabs([...tabs, { id: logTabId, type: 'logs', title: 'System Logs' }]);
        }
        setActiveTabId(logTabId);
    };

    const handleOpenSchema = async () => {
        // Open Database Schema Diagram tab
        const tabId = 'schema-diagram';
        const existingTab = tabs.find((t) => t.id === tabId);
        if (existingTab) {
            setActiveTabId(tabId);
        } else {
            // Fetch all table schemas first
            const connectionString = await api.getConnectionString(connection.id, connection.database_name);
            Promise.all(
                tables.map(async (tableName) => {
                    if (!tableSchemas[tableName]) {
                        try {
                            const schema = await api.getTableSchema(connectionString, tableName);
                            setTableSchemas((prev) => ({ ...prev, [tableName]: schema }));
                        } catch (e) {
                            console.error(`Failed to get schema for ${tableName}`, e);
                        }
                    }
                })
            ).then(() => {
                setTabs([...tabs, { id: tabId, type: 'schema-diagram', title: 'Database Schema' }]);
                setActiveTabId(tabId);
            });
        }
    };

    const workspaceContext: WorkspaceContextValue = {
        shell: {
            theme,
            setTheme,
            availableThemes,
            sidebarOpen,
            setSidebarOpen,
            zoomLevel: zoom,
            setZoom,
            enableChangeLog,
            setEnableChangeLog,
            defaultExportPath,
            setDefaultExportPath,
            showDbMenu,
            setShowDbMenu,
            showPreferences,
            setShowPreferences,
            showEditWindow,
            setShowEditWindow,
            isCapturing,
            setIsCapturing,
            toasts,
            onDismissToast: dismissToast,
        },
        connection: {
            connection,
            tables,
            tags,
            tableTags,
            savedConnections,
            onSwitchConnection: handleSwitchConnectionWrapper,
            onSwitchDatabase: handleSwitchDatabase,
            onAddConnection: () => openConnectionWindow(),
            onRefreshConnection: fetchTables,
            sessionId,
            refreshTrigger,
            connectionHealth,
            isReconnecting,
            currentDbName,
        },
        navigation: {
            tabs,
            activeTabId,
            activeTab,
            setActiveTabId,
            closeTab,
            pinTab,
            handleDragEnd,
            handleAddTableTab: guardWrite(() => handleAddTableTab(currentDbName), 'schemaWrite'),
            handleAddQuery,
            handleOpenLogs,
            handleOpenEditWindow: guardWrite(handleOpenInsertSidebar),
            handleOpenSchema,
            onRefresh: handleRefresh,
            onTableClick: handleTableClick,
            onTableDoubleClick: handleTableDoubleClick,
            onGetTableSchema: handleGetTableSchema,
            onEditTableSchema: guardWrite(handleEditTableSchema, 'schemaWrite'),
            onDuplicateTable: guardWrite(handleDuplicateTable, 'schemaWrite'),
            onTruncateTable: guardWrite(handleTruncateTable, 'schemaWrite'),
            onDropTable: guardWrite(handleDropTable, 'schemaWrite'),
            savedQueries,
            onQueryClick: handleOpenSavedQuery,
            onRunSavedQuery: handleRunSavedQuery,
            onDeleteQuery: handleDeleteQuery,
            tabQueries,
            setTabQueries,
            handleSaveQuery: () => setSaveModal({ type: 'query' }),
            handleUpdateQuery: tabs.find((tab) => tab.id === activeTabId)?.savedQueryId ? handleUpdateQuery : undefined,
            handleExportQuery,
        },
        data: {
            results,
            selectedIndices,
            setSelectedIndices,
            paginationMap,
            setPaginationMap,
            tableSchemas,
            logs,
            clearLogs,
            refreshLogs,
            tableCreatorStates,
            originalSchemas,
            setTableCreatorStates,
            resultsVisible,
            resultsHeight,
            isResizing,
            toggleResults,
            startResizing,
            handleInsertRow: guardWrite(handleInsertRow),
            handleDeleteRows: guardWrite(handleDeleteRows),
            handleCopy,
            handleExport,
            fetchTableData,
            setSortState,
            handleCellEdit: guardWrite(handleCellEdit),
            handleRowDelete: guardWrite(handleRowDelete),
            handleRunQuery: runQuery,
            handleTableCreated,
            handleSort,
            addToast,
            filtersMap,
            updateFilters,
            panelColumns,
            handlePanelSubmit: guardWrite(handlePanelSubmit),
        },
        changes: {
            pendingChanges,
            setPendingChanges,
            highlightRowIndex,
            showChangelog,
            setShowChangelog,
            handleConfirmChanges: guardWrite(handleConfirmChanges),
            handleDiscardChanges,
            handleRevertChange: handleRevertChangeWrapper,
            handleNavigateToChange: handleNavigateToChangeWrapper,
            handleExecuteConfirm: guardWrite(handleExecuteConfirm),
            handleExecuteDiscard,
            handleConfirmSelected: guardWrite(handleConfirmSelected),
            handleDiscardSelected,
            changelogConfirm: changeManager.changelogConfirm,
            setChangelogConfirm: changeManager.setChangelogConfirm,
            activeChangeOperationId,
            cancelActiveChangeOperation,
            tableConfirmModal,
            setTableConfirmModal,
            confirmTableOperation: guardWrite(confirmTableOperation, 'schemaWrite'),
            duplicateTableModal,
            setDuplicateTableModal,
            confirmDuplicateTable: guardWrite(confirmDuplicateTable, 'schemaWrite'),
            saveModal,
            setSaveModal,
            saveQuery: handleSaveQuery,
        },
    };

    return (
        <>
            <WorkspaceProviders value={workspaceContext}>
                <MainLayout />
            </WorkspaceProviders>

            {/* Error Summary Modal */}
            <ErrorSummaryModal
                isOpen={showErrorModal}
                onClose={() => setShowErrorModal(false)}
                errors={changeErrors}
                onRetryWithFKDisabled={(errors) => {
                    setShowErrorModal(false);
                    retryWithFKDisabled(errors, addLog);
                }}
            />
        </>
    );
};
