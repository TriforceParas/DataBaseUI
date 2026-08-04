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
    | 'onGetTableSchema'
    | 'onEditTableSchema'
    | 'onDuplicateTable'
    | 'onTruncateTable'
    | 'onDropTable'
    | 'savedQueries'
    | 'savedFunctions'
    | 'onQueryClick'
    | 'onFunctionClick'
    | 'onDeleteQuery'
    | 'onDeleteFunction'
    | 'onEditFunction'
    | 'tabQueries'
    | 'setTabQueries'
    | 'handleAddQuery'
    | 'handleSaveQuery'
    | 'handleSaveFunction'
    | 'handleUpdateQuery'
    | 'handleUpdateFunction'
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
    | 'activeDropdown'
    | 'setActiveDropdown'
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
    | 'saveFunction'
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

export const useWorkspaceShell = () => required(useContext(ShellContext), 'useWorkspaceShell');
export const useConnectionWorkspace = () => required(useContext(ConnectionContext), 'useConnectionWorkspace');
export const useWorkspaceNavigation = () => required(useContext(NavigationContext), 'useWorkspaceNavigation');
export const useWorkspaceData = () => required(useContext(DataContext), 'useWorkspaceData');
export const useWorkspaceChanges = () => required(useContext(ChangesContext), 'useWorkspaceChanges');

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
