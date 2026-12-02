/**
 * Tab Management Hook
 *
 * Manages editor tabs including creation, activation, closing,
 * drag-and-drop reordering, and saved query/function tab state.
 */

import { useState, useCallback } from 'react';
import { type TabItem, type SavedQuery } from '../types/index';
import { type DragEndEvent } from '@dnd-kit/core';
import { arrayMove } from '@dnd-kit/sortable';

export const useTabs = () => {
    const [tabs, setTabs] = useState<TabItem[]>([]);
    const [activeTabId, setActiveTabId] = useState<string>('');
    const [tabQueries, setTabQueries] = useState<Record<string, string>>({});

    const activeTab = tabs.find((t) => t.id === activeTabId);

    const handleAddTableTab = useCallback((databaseName?: string) => {
        const newTabId = `create-table-${Date.now()}`;
        setTabs((prev) => [...prev, { id: newTabId, type: 'create-table', title: 'New Table', databaseName }]);
        setActiveTabId(newTabId);
    }, []);

    const handleAddQuery = useCallback(() => {
        const newTabId = `query - ${Date.now()} `;
        setTabs((prev) => [...prev, { id: newTabId, type: 'query', title: 'New Query', isPreview: false }]);
        setActiveTabId(newTabId);
    }, []);

    const closeTab = useCallback(
        (e: React.MouseEvent, id: string) => {
            e.stopPropagation();
            setTabs((prev) => {
                const newTabs = prev.filter((t) => t.id !== id);
                if (activeTabId === id && newTabs.length > 0) {
                    return newTabs;
                }
                return newTabs;
            });

            if (activeTabId === id) {
                setTabs((prev) => {
                    const idx = prev.findIndex((t) => t.id === id);
                    const newTabs = prev.filter((t) => t.id !== id);
                    let nextId = '1';
                    if (newTabs.length > 0) {
                        const nextIdx = Math.max(0, idx - 1);
                        nextId = newTabs[nextIdx] ? newTabs[nextIdx].id : newTabs[0].id;
                    }
                    setActiveTabId(nextId);
                    return newTabs;
                });
            } else {
                setTabs((prev) => prev.filter((t) => t.id !== id));
            }
        },
        [activeTabId]
    );

    const handleDragEnd = useCallback((event: DragEndEvent) => {
        const { active, over } = event;
        if (over && active.id !== over.id) {
            setTabs((items) => {
                const oldIndex = items.findIndex((item) => item.id === active.id);
                const newIndex = items.findIndex((item) => item.id === over.id);
                return arrayMove(items, oldIndex, newIndex);
            });
        }
    }, []);

    /** Opens a saved query in its own tab (reusing one that is already open) and returns the tab ID. */
    const handleOpenSavedQuery = useCallback(
        (query: SavedQuery): string => {
            const existing = tabs.find((t) => t.savedQueryId === query.id);
            if (existing) {
                setActiveTabId(existing.id);
                return existing.id;
            }
            const tabId = `query-${query.id}-${Date.now()}`;
            setTabQueries((q) => ({ ...q, [tabId]: query.query }));
            setTabs((prev) => [...prev, { id: tabId, type: 'query', title: query.name, savedQueryId: query.id }]);
            setActiveTabId(tabId);
            return tabId;
        },
        [tabs]
    );

    return {
        tabs,
        setTabs,
        activeTabId,
        setActiveTabId,
        tabQueries,
        setTabQueries,
        activeTab,
        handleAddTableTab,
        handleAddQuery,
        closeTab,
        handleDragEnd,
        handleOpenSavedQuery,
    };
};
