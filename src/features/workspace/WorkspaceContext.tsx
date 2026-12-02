import { createContext, useContext, type ReactNode } from 'react';
import { type MainLayoutProps } from '../../components/layout/MainLayout';

export type ShellContextValue = Pick<
    MainLayoutProps,
    | 'theme'
    | 'setTheme'
    | 'availableThemes'
    | 'sidebarOpen'
    | 'setSidebarOpen'
    | 'zoomLevel'
    | 'setZoom'
    | 'enableChangeLog'
    | 'setEnableChangeLog'
    | 'defaultExportPath'
    | 'setDefaultExportPath'
    | 'showDbMenu'
    | 'setShowDbMenu'
    | 'showPreferences'
    | 'setShowPreferences'
    | 'showEditWindow'
    | 'setShowEditWindow'
    | 'isCapturing'
    | 'setIsCapturing'
    | 'toasts'
    | 'onDismissToast'
>;

export type ConnectionContextValue = Pick<
    MainLayoutProps,
    | 'connection'
    | 'tables'
    | 'tags'
    | 'tableTags'
    | 'savedConnections'
    | 'onSwitchConnection'
    | 'onSwitchDatabase'
    | 'onAddConnection'
    | 'onRefreshConnection'
    | 'sessionId'
    | 'refreshTrigger'
    | 'connectionHealth'
    | 'isReconnecting'
    | 'currentDbName'
>;

export type NavigationContextValue = Pick<
    MainLayoutProps,
    | 'tabs'
    | 'activeTabId'
    | 'activeTab'
    | 'setActiveTabId'
    | 'closeTab'
    | 'pinTab'
    | 'handleDragEnd'
    | 'handleAddTableTab'
    | 'handleAddQuery'
    | 'handleOpenLogs'
    | 'handleOpenEditWindow'
    | 'handleOpenSchema'
    | 'onRefresh'
    | 'onTableClick'
    | 'onTableDoubleClick'
    | 'onGetTableSchema'
    | 'onEditTableSchema'
    | 'onDuplicateTable'
    | 'onTruncateTable'
    | 'onDropTable'
    | 'savedQueries'
    | 'onQueryClick'
    | 'onRunSavedQuery'
    | 'onDeleteQuery'
    | 'tabQueries'
    | 'setTabQueries'
    | 'handleAddQuery'
    | 'handleSaveQuery'
    | 'handleUpdateQuery'
    | 'handleExportQuery'
>;

export type DataContextValue = Pick<
    MainLayoutProps,
    | 'results'
    | 'selectedIndices'
    | 'setSelectedIndices'
    | 'paginationMap'
    | 'setPaginationMap'
    | 'tableSchemas'
    | 'logs'
    | 'clearLogs'
    | 'refreshLogs'
    | 'tableCreatorStates'
    | 'originalSchemas'
    | 'setTableCreatorStates'
    | 'resultsVisible'
    | 'resultsHeight'
    | 'isResizing'
    | 'toggleResults'
    | 'startResizing'
    | 'handleInsertRow'
    | 'handleDeleteRows'
    | 'handleCopy'
    | 'handleExport'
    | 'fetchTableData'
    | 'setSortState'
    | 'handleCellEdit'
    | 'handleRowDelete'
    | 'handleRunQuery'
    | 'handleTableCreated'
    | 'handleSort'
    | 'addToast'
    | 'filtersMap'
    | 'updateFilters'
    | 'panelColumns'
    | 'handlePanelSubmit'
>;

export type ChangesContextValue = Pick<
    MainLayoutProps,
    | 'pendingChanges'
    | 'setPendingChanges'
    | 'highlightRowIndex'
    | 'showChangelog'
    | 'setShowChangelog'
    | 'handleConfirmChanges'
    | 'handleDiscardChanges'
    | 'handleRevertChange'
    | 'handleNavigateToChange'
    | 'handleExecuteConfirm'
    | 'handleExecuteDiscard'
    | 'handleConfirmSelected'
    | 'handleDiscardSelected'
    | 'changelogConfirm'
    | 'setChangelogConfirm'
    | 'activeChangeOperationId'
    | 'cancelActiveChangeOperation'
    | 'tableConfirmModal'
    | 'setTableConfirmModal'
    | 'confirmTableOperation'
    | 'duplicateTableModal'
    | 'setDuplicateTableModal'
    | 'confirmDuplicateTable'
    | 'saveModal'
    | 'setSaveModal'
    | 'saveQuery'
>;

export interface WorkspaceContextValue {
    shell: ShellContextValue;
    connection: ConnectionContextValue;
    navigation: NavigationContextValue;
    data: DataContextValue;
    changes: ChangesContextValue;
}

const ShellContext = createContext<ShellContextValue | null>(null);
const ConnectionContext = createContext<ConnectionContextValue | null>(null);
const NavigationContext = createContext<NavigationContextValue | null>(null);
const DataContext = createContext<DataContextValue | null>(null);
const ChangesContext = createContext<ChangesContextValue | null>(null);

const required = <T,>(value: T | null, name: string): T => {
    if (value === null) throw new Error(`${name} must be used inside WorkspaceProviders`);
    return value;
};

const useWorkspaceShell = () => required(useContext(ShellContext), 'useWorkspaceShell');
export const useConnectionWorkspace = () => required(useContext(ConnectionContext), 'useConnectionWorkspace');
const useWorkspaceNavigation = () => required(useContext(NavigationContext), 'useWorkspaceNavigation');
/** Name of the table open in the active tab, or undefined (also outside a workspace). */
export const useActiveTableName = () => {
    const activeTab = useContext(NavigationContext)?.activeTab;
    return activeTab?.type === 'table' ? activeTab.title : undefined;
};
export const useWorkspaceData = () => required(useContext(DataContext), 'useWorkspaceData');
const useWorkspaceChanges = () => required(useContext(ChangesContext), 'useWorkspaceChanges');

export const useWorkspaceLayout = (): MainLayoutProps => ({
    ...useWorkspaceShell(),
    ...useConnectionWorkspace(),
    ...useWorkspaceNavigation(),
    ...useWorkspaceData(),
    ...useWorkspaceChanges(),
});

export const WorkspaceProviders = ({ value, children }: { value: WorkspaceContextValue; children: ReactNode }) => (
    <ShellContext.Provider value={value.shell}>
        <ConnectionContext.Provider value={value.connection}>
            <NavigationContext.Provider value={value.navigation}>
                <DataContext.Provider value={value.data}>
                    <ChangesContext.Provider value={value.changes}>{children}</ChangesContext.Provider>
                </DataContext.Provider>
            </NavigationContext.Provider>
        </ConnectionContext.Provider>
    </ShellContext.Provider>
);
