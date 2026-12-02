import { beforeEach, describe, expect, it } from 'vitest';
import { type TabItem } from '../types';
import {
    forgetWorkspace,
    recallTabs,
    rememberTabs,
    requestTabRestore,
    takeTabRestoreRequest,
    toRememberedTabs,
} from './workspaceMemory';

const tabs: TabItem[] = [
    { id: 'table-shop-orders', type: 'table', title: 'orders', databaseName: 'shop' },
    { id: 'query-1', type: 'query', title: 'New Query' },
    { id: 'query-7-1', type: 'query', title: 'Weekly revenue', savedQueryId: 7 },
    { id: 'create-table-1', type: 'create-table', title: 'New Table' },
];

describe('workspace memory', () => {
    beforeEach(() => localStorage.clear());

    it('keeps only tables and saved queries', () => {
        expect(toRememberedTabs(tabs)).toEqual([
            { kind: 'table', title: 'orders', databaseName: 'shop' },
            { kind: 'saved-query', title: 'Weekly revenue', savedQueryId: 7 },
        ]);
    });

    it('round-trips per connection and clears when no tabs are open', () => {
        rememberTabs(3, tabs);
        expect(recallTabs(3)).toHaveLength(2);
        expect(recallTabs(4)).toEqual([]);
        rememberTabs(3, []);
        expect(recallTabs(3)).toEqual([]);
    });

    it('ignores corrupt or tampered storage', () => {
        localStorage.setItem('dbplus.workspace.5.tabs', '{not json');
        expect(recallTabs(5)).toEqual([]);
        localStorage.setItem('dbplus.workspace.5.tabs', JSON.stringify([{ kind: 'table' }, { kind: 'x', title: 'a' }]));
        expect(recallTabs(5)).toEqual([]);
    });

    it('treats a restore request as one-shot', () => {
        expect(takeTabRestoreRequest(9)).toBe(false);
        requestTabRestore(9);
        expect(takeTabRestoreRequest(9)).toBe(true);
        expect(takeTabRestoreRequest(9)).toBe(false);
    });

    it('forgets everything for a deleted connection', () => {
        rememberTabs(2, tabs);
        requestTabRestore(2);
        forgetWorkspace(2);
        expect(recallTabs(2)).toEqual([]);
        expect(takeTabRestoreRequest(2)).toBe(false);
    });
});
