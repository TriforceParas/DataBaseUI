/**
 * Keeps a connection's open tabs in workspace memory, and reopens them once when the welcome
 * screen's "Continue" asked for it. "Start fresh" (no request) opens an empty workspace.
 */
import { useEffect, useRef, type Dispatch, type SetStateAction } from 'react';
import { type SavedQuery, type TabItem } from '../types';
import { recallTabs, rememberTabs, takeTabRestoreRequest } from '../utils/workspaceMemory';

interface Options {
    connectionId: number;
    currentDbName: string;
    tabs: TabItem[];
    setTabs: Dispatch<SetStateAction<TabItem[]>>;
    setActiveTabId: Dispatch<SetStateAction<string>>;
    savedQueries: SavedQuery[];
    openSavedQuery: (query: SavedQuery) => string;
}

export const useRememberedTabs = ({
    connectionId,
    currentDbName,
    tabs,
    setTabs,
    setActiveTabId,
    savedQueries,
    openSavedQuery,
}: Options) => {
    const pendingSavedQueryIds = useRef<number[]>([]);

    // Restore once per window: the request is consumed, so later database switches don't re-run it.
    useEffect(() => {
        if (!takeTabRestoreRequest(connectionId)) return;
        const remembered = recallTabs(connectionId);
        const tableTabs = remembered
            .filter((tab) => tab.kind === 'table' && (!tab.databaseName || tab.databaseName === currentDbName))
            .map<TabItem>((tab) => ({
                id: `table-${currentDbName}-${tab.title}`,
                type: 'table',
                title: tab.title,
                isPreview: false,
                databaseName: currentDbName,
            }))
            .filter((tab, index, all) => all.findIndex((other) => other.id === tab.id) === index);
        pendingSavedQueryIds.current = remembered.flatMap((tab) =>
            tab.kind === 'saved-query' && typeof tab.savedQueryId === 'number' ? [tab.savedQueryId] : []
        );
        if (tableTabs.length > 0) {
            setTabs(tableTabs);
            setActiveTabId(tableTabs[0].id);
        }
    }, [connectionId, currentDbName, setTabs, setActiveTabId]);

    // Saved queries load asynchronously; reopen remembered ones as soon as they are available.
    useEffect(() => {
        if (pendingSavedQueryIds.current.length === 0 || savedQueries.length === 0) return;
        const ids = pendingSavedQueryIds.current;
        pendingSavedQueryIds.current = [];
        for (const id of ids) {
            const query = savedQueries.find((item) => item.id === id);
            if (query) openSavedQuery(query);
        }
    }, [savedQueries, openSavedQuery]);

    // Remember tab changes, skipping the initial empty render so it can't wipe what we restore.
    const skipFirstSave = useRef(true);
    useEffect(() => {
        if (skipFirstSave.current) {
            skipFirstSave.current = false;
            return;
        }
        rememberTabs(connectionId, tabs);
    }, [connectionId, tabs]);
};
