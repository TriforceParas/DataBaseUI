/**
 * Remembers which tabs were open per connection so the welcome screen can offer "Continue"
 * (reopen them) or "Start fresh". Only tabs that can be rebuilt from persisted data are kept:
 * tables and saved queries. Unsaved query text is never written here.
 *
 * Workspace windows share the app origin's localStorage, so the welcome window can request a
 * restore and the workspace window it opens picks the request up once.
 */
import { type TabItem } from '../types';

export interface RememberedTab {
    kind: 'table' | 'saved-query';
    title: string;
    databaseName?: string;
    savedQueryId?: number;
}

const MAX_REMEMBERED_TABS = 12;
const tabsKey = (connectionId: number) => `dbplus.workspace.${connectionId}.tabs`;
const restoreKey = (connectionId: number) => `dbplus.workspace.${connectionId}.restore`;

const isRememberedTab = (value: unknown): value is RememberedTab => {
    if (!value || typeof value !== 'object') return false;
    const tab = value as Record<string, unknown>;
    if (typeof tab.title !== 'string' || !tab.title) return false;
    if (tab.kind === 'table') return tab.databaseName === undefined || typeof tab.databaseName === 'string';
    return tab.kind === 'saved-query' && typeof tab.savedQueryId === 'number';
};

export const toRememberedTabs = (tabs: TabItem[]): RememberedTab[] =>
    tabs
        .flatMap((tab): RememberedTab[] => {
            if (tab.type === 'table') return [{ kind: 'table', title: tab.title, databaseName: tab.databaseName }];
            if (tab.type === 'query' && typeof tab.savedQueryId === 'number') {
                return [{ kind: 'saved-query', title: tab.title, savedQueryId: tab.savedQueryId }];
            }
            return [];
        })
        .slice(0, MAX_REMEMBERED_TABS);

export const rememberTabs = (connectionId: number, tabs: TabItem[]) => {
    const remembered = toRememberedTabs(tabs);
    try {
        if (remembered.length > 0) localStorage.setItem(tabsKey(connectionId), JSON.stringify(remembered));
        else localStorage.removeItem(tabsKey(connectionId));
    } catch {
        // Storage unavailable: Continue simply has nothing to restore.
    }
};

export const recallTabs = (connectionId: number): RememberedTab[] => {
    try {
        const raw = localStorage.getItem(tabsKey(connectionId));
        if (!raw) return [];
        const parsed: unknown = JSON.parse(raw);
        return Array.isArray(parsed) ? parsed.filter(isRememberedTab).slice(0, MAX_REMEMBERED_TABS) : [];
    } catch {
        return [];
    }
};

/** Asks the next workspace window for this connection to reopen the remembered tabs. */
export const requestTabRestore = (connectionId: number) => {
    try {
        localStorage.setItem(restoreKey(connectionId), '1');
    } catch {
        // Without storage the workspace opens fresh.
    }
};

/** Returns whether a restore was requested, and clears the request so it applies once. */
export const takeTabRestoreRequest = (connectionId: number): boolean => {
    try {
        const requested = localStorage.getItem(restoreKey(connectionId)) === '1';
        localStorage.removeItem(restoreKey(connectionId));
        return requested;
    } catch {
        return false;
    }
};

export const forgetWorkspace = (connectionId: number) => {
    try {
        localStorage.removeItem(tabsKey(connectionId));
        localStorage.removeItem(restoreKey(connectionId));
    } catch {
        // Nothing to clean up.
    }
};
