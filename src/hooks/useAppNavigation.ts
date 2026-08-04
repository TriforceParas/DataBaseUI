/**
 * App Navigation Hook
 *
 * Handles navigation between tables, tabs, and connections.
 * Manages preview/pin tab logic and unsaved changes warnings.
 */

import { useCallback } from 'react';
import { type Connection, type Tab, type PendingChange, type QueryResult } from '../types/index';

interface UseAppNavigationProps {
    tabs: Tab[];
    setTabs: React.Dispatch<React.SetStateAction<Tab[]>>;
    setActiveTabId: (id: string) => void;
    results: Record<string, { data: QueryResult | null; loading: boolean; error: string | null }>;
    setResults: React.Dispatch<
        React.SetStateAction<Record<string, { data: QueryResult | null; loading: boolean; error: string | null }>>
    >;
    pendingChanges: Record<string, PendingChange[]>;
    setHighlightRowIndex: React.Dispatch<React.SetStateAction<number | null>>;
    onSwitchConnection: (conn: Connection) => void;
}

interface UseAppNavigationReturn {
    handleTableClick: (tableName: string) => void;
    pinTab: (tabId: string) => void;
    handleOpenLogs: () => void;
    handleSwitchConnectionWrapper: (conn: Connection) => void;
    handleNavigateToChangeWrapper: (tabId: string, rowIndex: number) => void;
}

export const useAppNavigation = ({
    tabs,
    setTabs,
    setActiveTabId,
    results,
    setResults,
    pendingChanges,
    setHighlightRowIndex,
    onSwitchConnection,
}: UseAppNavigationProps): UseAppNavigationReturn => {
    const handleTableClick = useCallback(
        (tableName: string) => {
            const existingPinned = tabs.find((t) => t.title === tableName && t.type === 'table' && !t.isPreview);
            if (existingPinned) {
                setActiveTabId(existingPinned.id);
                return;
            }

            const existingPreview = tabs.find((t) => t.title === tableName && t.type === 'table' && t.isPreview);
            if (existingPreview) {
                setActiveTabId(existingPreview.id);
                return;
            }

            const previewTab = tabs.find((t) => t.isPreview);

            if (previewTab) {
                setTabs(
                    tabs.map((t) =>
                        t.id === previewTab.id
                            ? { ...t, id: `table-${tableName}`, title: tableName, isPreview: true }
                            : t
                    )
                );
                const newResults = { ...results };
                delete newResults[previewTab.id];
                setResults(newResults);
                setActiveTabId(`table-${tableName}`);
            } else {
                // Create new preview tab
                const newTabId = `table-${tableName}`;
                setTabs([...tabs, { id: newTabId, type: 'table', title: tableName, isPreview: true }]);
                setActiveTabId(newTabId);
            }
        },
        [tabs, setTabs, setActiveTabId, results, setResults]
    );

    const pinTab = useCallback(
        (tabId: string) => {
            setTabs(tabs.map((t) => (t.id === tabId ? { ...t, isPreview: false } : t)));
        },
        [tabs, setTabs]
    );

    const handleOpenLogs = useCallback(() => {
        const existingLogTab = tabs.find((t) => t.type === 'logs');
        if (existingLogTab) {
            setActiveTabId(existingLogTab.id);
        } else {
            const newTabId = `logs-${Date.now()}`;
            setTabs([...tabs, { id: newTabId, type: 'logs', title: 'Logs' }]);
            setActiveTabId(newTabId);
        }
    }, [tabs, setTabs, setActiveTabId]);

    const handleSwitchConnectionWrapper = useCallback(
        (conn: Connection) => {
            const hasChanges = Object.values(pendingChanges).some((list) => list.length > 0);
            if (hasChanges) {
                if (!confirm('You have unsaved changes that will be lost. Continue switching connection?')) {
                    return;
                }
            }
            onSwitchConnection(conn);
        },
        [pendingChanges, onSwitchConnection]
    );

    const handleNavigateToChangeWrapper = useCallback(
        (tabId: string, rowIndex: number) => {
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
            setHighlightRowIndex(rowIndex);
            setTimeout(() => setHighlightRowIndex(null), 2000);
        },
        [tabs, pendingChanges, setActiveTabId, setHighlightRowIndex, handleTableClick]
    );

    return {
        handleTableClick,
        pinTab,
        handleOpenLogs,
        handleSwitchConnectionWrapper,
        handleNavigateToChangeWrapper,
    };
};
