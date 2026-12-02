import React, { useState, useEffect, useMemo, useRef, useCallback } from 'react';
import styles from '../../styles/MainLayout.module.css';
import { type Connection, type Tag, type SavedQuery, type SidebarView } from '../../types/index';
import { Icons } from '../../assets/icons';
import * as api from '../../api';
import { TagManager } from './TagManager';
import { ConfirmModal } from '../modals/ConfirmModal';
import { DatabaseManagementModal } from '../modals/DatabaseManagementModal';
import {
    DndContext,
    type DragEndEvent,
    type DragStartEvent,
    DragOverlay,
    useSensor,
    useSensors,
    PointerSensor,
    KeyboardSensor,
    pointerWithin,
    type Modifier,
} from '@dnd-kit/core';
import { Portal } from '../common/Portal';
import { ContextMenu } from '../common/ContextMenu';
import { MenuItem, MenuSeparator } from '../common/Menu';
import { handleMenuKeyNavigation } from '../common/menuKeyboard';
import menuStyles from '../../styles/Menu.module.css';
import { CollapsibleSection, DraggableTableItem, SavedQueryItem, TagGroup } from './SidebarItems';

interface SidebarProps {
    sidebarOpen: boolean;
    connection: Connection;
    sessionId?: string | null;
    savedConnections: Connection[];
    onSwitchConnection: (conn: Connection) => void;
    onSwitchDatabase: (dbName: string) => void;
    onTableClick: (tableName: string) => void;
    onTableDoubleClick: (tableName: string) => void;
    onAddConnection: () => void;
    refreshTrigger?: number;
    // Table context menu actions
    onGetTableSchema?: (tableName: string) => void;
    onEditTableSchema?: (tableName: string) => void;
    onDuplicateTable?: (tableName: string) => void;
    onTruncateTable?: (tableName: string) => void;
    onDropTable?: (tableName: string) => void;
    style?: React.CSSProperties;
    // Saved queries and functions
    savedQueries?: SavedQuery[];
    onQueryClick?: (query: SavedQuery) => void;
    /** Opens the saved query and runs it immediately. */
    onRunSavedQuery?: (query: SavedQuery) => void;
    onDeleteQuery?: (id: number) => void;
    // Search
    searchQuery?: string;
}

type SidebarContextMenu = {
    x: number;
    y: number;
} & ({ type: 'table'; data: string } | { type: 'tag'; data: Tag } | { type: 'query'; data: SavedQuery });

type SidebarContextData = {
    table: string;
    tag: Tag;
    query: SavedQuery;
};

export const Sidebar: React.FC<SidebarProps> = ({
    sidebarOpen,
    connection,
    sessionId /* savedConnections, */,
    /* onSwitchConnection, */ onSwitchDatabase,
    onTableClick,
    onTableDoubleClick,
    /* onAddConnection, */ refreshTrigger,
    onGetTableSchema,
    onEditTableSchema,
    onDuplicateTable,
    onTruncateTable,
    onDropTable,
    savedQueries = [],
    onQueryClick,
    onRunSavedQuery,
    onDeleteQuery,
    searchQuery = '',
}) => {
    const [viewMode, setViewMode] = useState<'az' | 'tags'>('az');
    const [showConnDropdown, setShowConnDropdown] = useState(false);
    const [viewData, setViewData] = useState<SidebarView>({ groups: [], untagged: [], databases: [] });
    const [showDatabaseManager, setShowDatabaseManager] = useState(false);

    // Global Context Menu State
    const [contextMenu, setContextMenu] = useState<SidebarContextMenu | null>(null);

    // Close on outside click
    useEffect(() => {
        const handleClickOutside = (event: MouseEvent) => {
            const target = event.target as HTMLElement;
            if (
                showConnDropdown &&
                !target.closest('[data-conn-dropdown="true"]') &&
                !target.closest('[data-conn-trigger="true"]')
            ) {
                setShowConnDropdown(false);
            }
            if (contextMenu && !target.closest('[data-context-menu="true"]')) {
                setContextMenu(null);
            }
        };
        document.addEventListener('mousedown', handleClickOutside);
        return () => document.removeEventListener('mousedown', handleClickOutside);
    }, [showConnDropdown, contextMenu]);

    const handleContextMenu = <T extends keyof SidebarContextData>(
        e: React.MouseEvent,
        type: T,
        data: SidebarContextData[T]
    ) => {
        e.preventDefault();
        e.stopPropagation();
        setContextMenu({
            x: e.clientX,
            y: e.clientY,
            type,
            data,
        } as SidebarContextMenu);
    };

    const [showTagManager, setShowTagManager] = useState(false);
    const [editingTag, setEditingTag] = useState<Tag | undefined>(undefined);
    const [confirmModal, setConfirmModal] = useState<{ tag: Tag } | null>(null);
    const [activeDragItem, setActiveDragItem] = useState<{
        id: string;
        tableName: string;
        width: number;
        height: number;
    } | null>(null);

    // Expansion State - persists during session
    const [expandedSections, setExpandedSections] = useState<Set<string>>(new Set(['az-tables', 'tag-untagged']));

    const toggleSection = (id: string) => {
        setExpandedSections((prev) => {
            const next = new Set(prev);
            if (next.has(id)) {
                next.delete(id);
            } else {
                next.add(id);
            }
            return next;
        });
    };

    // Handle Edit Tag
    const handleEditTag = (tag: Tag) => {
        setEditingTag(tag);
        setShowTagManager(true);
    };

    // Handle Delete Tag - show confirmation modal
    const handleDeleteTag = (tag: Tag) => {
        setConfirmModal({ tag });
    };

    // Confirm delete tag action
    const confirmDeleteTag = async () => {
        if (!confirmModal) return;
        try {
            await api.deleteTag(confirmModal.tag.id);
            fetchSidebarView(true);
        } catch (e) {
            console.error('Failed to delete tag:', e);
        }
        setConfirmModal(null);
    };

    // DnD Sensors
    const sensors = useSensors(
        useSensor(PointerSensor, { activationConstraint: { distance: 5 } }),
        useSensor(KeyboardSensor)
    );
    const restrictTableDragToVerticalAxis: Modifier = ({ transform }) => ({
        ...transform,
        x: 0,
    });

    // Debounce rapid changes and allow a newly selected session/database to
    // supersede an older request that is still in flight.
    const fetchTimeoutRef = useRef<ReturnType<typeof setTimeout> | null>(null);
    const requestSequenceRef = useRef(0);
    const lastFetchParamsRef = useRef<string>('');

    const getCurrentDatabase = useCallback(() => {
        if (!connection) return undefined;
        if (connection.db_type === 'sqlite') {
            return connection.host;
        }
        return connection.database_name;
    }, [connection]);

    const fetchSidebarView = useCallback(
        async (force = false) => {
            // The backend sidebar API accepts only an authenticated session.
            // Waiting here prevents the initial workspace render from consuming
            // the one fetch attempt before useSession has finished connecting.
            if (!sessionId) return;

            // Create a unique key for current params to dedupe identical requests
            const dbName = getCurrentDatabase();
            const fetchKey = `${connection.id}-${dbName}-${sessionId}-${searchQuery}`;

            // Skip if same params and not forced
            if (!force && fetchKey === lastFetchParamsRef.current) {
                return;
            }

            lastFetchParamsRef.current = fetchKey;
            const requestSequence = ++requestSequenceRef.current;

            try {
                const data = await api.getSidebarView({
                    connectionId: connection.id,
                    connectionString: sessionId || undefined,
                    databaseName: dbName,
                    searchQuery,
                });
                if (requestSequence === requestSequenceRef.current) {
                    setViewData(data);
                }
            } catch (e) {
                if (requestSequence === requestSequenceRef.current) {
                    console.error('Failed to fetch sidebar view', e);
                }
            }
        },
        [connection.id, getCurrentDatabase, sessionId, searchQuery]
    );

    // Track previous refreshTrigger to detect changes
    const prevRefreshTriggerRef = useRef(refreshTrigger);

    // Debounced effect for fetching sidebar view
    useEffect(() => {
        // Clear any pending fetch
        if (fetchTimeoutRef.current) {
            clearTimeout(fetchTimeoutRef.current);
        }

        if (!sessionId) {
            requestSequenceRef.current += 1;
            lastFetchParamsRef.current = '';
            setViewData({ groups: [], untagged: [], databases: [] });
            return;
        }

        // Check if refreshTrigger changed (force refresh)
        const shouldForce = prevRefreshTriggerRef.current !== refreshTrigger;
        prevRefreshTriggerRef.current = refreshTrigger;

        // Debounce the fetch to avoid rapid consecutive calls
        fetchTimeoutRef.current = setTimeout(() => {
            fetchSidebarView(shouldForce);
        }, 50); // Small debounce to batch rapid state changes

        return () => {
            if (fetchTimeoutRef.current) {
                clearTimeout(fetchTimeoutRef.current);
            }
        };
    }, [connection.id, connection.database_name, sessionId, refreshTrigger, searchQuery, fetchSidebarView]);

    const handleDragStart = (event: DragStartEvent) => {
        const initialRect = event.active.rect.current.initial;
        const activeId = String(event.active.id);
        setActiveDragItem({
            id: activeId,
            tableName: String(event.active.data.current?.tableName ?? '') || activeId.replace(/^table-/, ''),
            width: initialRect?.width ?? 220,
            height: initialRect?.height ?? 32,
        });
    };

    const handleDragEnd = async (event: DragEndEvent) => {
        setActiveDragItem(null);
        const { active, over } = event;
        if (!over) return;

        const tableName = active.data.current?.tableName;
        const fromTagId = active.data.current?.fromTagId; // Draggable always uses fromTagId
        const toTagId = over.data.current?.tagId;

        // Moving between tags (Assign/Re-assign)
        if (tableName && toTagId !== undefined) {
            // If dropping on same tag, do nothing (no reordering)
            if (fromTagId === toTagId) return;

            const dbName = getCurrentDatabase();
            if (!dbName) return;

            // Optimistic Update
            setViewData((prev) => {
                const nextGroups = prev.groups.map((g) => {
                    let newTables = g.tables;
                    // Remove from source if it was a tag
                    if (fromTagId && g.tag.id === fromTagId) {
                        newTables = newTables.filter((t) => t !== tableName);
                    }
                    // Add to dest if it is a tag
                    if (toTagId && g.tag.id === toTagId) {
                        if (!newTables.includes(tableName)) {
                            newTables = [...newTables, tableName].sort();
                        }
                    }
                    return { ...g, tables: newTables };
                });

                let nextUntagged = prev.untagged;
                // Remove from source if it was untagged
                if (!fromTagId) {
                    nextUntagged = nextUntagged.filter((t) => t !== tableName);
                }
                // Add to dest if it is untagged
                if (!toTagId) {
                    if (!nextUntagged.includes(tableName)) {
                        nextUntagged = [...nextUntagged, tableName].sort();
                    }
                }

                return { ...prev, groups: nextGroups, untagged: nextUntagged };
            });

            try {
                if (fromTagId) {
                    await api.removeTagFromTable(connection.id, dbName, tableName, fromTagId);
                }
                if (toTagId) {
                    await api.assignTag(connection.id, dbName, tableName, toTagId);
                }
                fetchSidebarView(true);
            } catch (e) {
                console.error('Error during drag operation:', e);
                fetchSidebarView(true);
            }
        }
    };

    const handleDragCancel = () => {
        setActiveDragItem(null);
    };

    const { groups, untagged, databases: availableDatabases } = viewData;

    const filteredTables = useMemo(() => {
        const all = new Set<string>();
        groups.forEach((g) => g.tables.forEach((t) => all.add(t)));
        untagged.forEach((t) => all.add(t));
        return Array.from(all).sort();
    }, [groups, untagged]);

    const filteredQueries = useMemo(
        () =>
            searchQuery
                ? savedQueries.filter((q) => q.name.toLowerCase().includes(searchQuery.toLowerCase()))
                : savedQueries,
        [searchQuery, savedQueries]
    );

    const isSearching = searchQuery.length > 0;

    return (
        <div className={`${styles.sidebar} ${!sidebarOpen ? styles.closed : ''}`}>
            <div
                className={styles.sidebarConnection}
                onClick={() => setShowConnDropdown(!showConnDropdown)}
                data-conn-trigger="true" // Ensure trigger is marked
                style={{ position: 'relative' }}
            >
                <Icons.Database size={15} className={styles.sidebarConnectionIcon} />
                <div style={{ display: 'flex', flexDirection: 'column', overflow: 'hidden' }}>
                    <span
                        style={{
                            fontWeight: 600,
                            fontSize: '0.86rem',
                            overflow: 'hidden',
                            textOverflow: 'ellipsis',
                            whiteSpace: 'nowrap',
                            marginRight: '0.5rem',
                        }}
                    >
                        {getCurrentDatabase() || (
                            <i style={{ color: 'var(--text-muted)', fontWeight: 400, opacity: 0.8 }}>Select Database</i>
                        )}
                    </span>
                </div>
                <Icons.ChevronDown size={14} style={{ opacity: 0.5, marginLeft: 'auto' }} />

                {/* Database switcher */}
                {showConnDropdown && (
                    <div
                        role="menu"
                        aria-label="Databases"
                        className={`${menuStyles.panel} ${styles.dbMenu}`}
                        data-conn-dropdown="true"
                        onClick={(e) => e.stopPropagation()}
                        onKeyDown={(e) => {
                            if (e.key === 'Escape') setShowConnDropdown(false);
                            else handleMenuKeyNavigation(e);
                        }}
                    >
                        <div className={styles.menuSectionLabel}>Databases</div>
                        <div className={styles.dbMenuList}>
                            {availableDatabases.map((db) => (
                                <MenuItem
                                    key={db}
                                    icon={<Icons.Database size={14} />}
                                    selected={connection.database_name === db}
                                    onSelect={() => {
                                        onSwitchDatabase(db);
                                        setShowConnDropdown(false);
                                    }}
                                >
                                    {db}
                                </MenuItem>
                            ))}
                            {availableDatabases.length === 0 && (
                                <div className={styles.menuEmpty}>No databases found</div>
                            )}
                        </div>
                        <MenuSeparator />
                        <MenuItem
                            icon={<Icons.Settings size={14} />}
                            onSelect={() => {
                                setShowDatabaseManager(true);
                                setShowConnDropdown(false);
                            }}
                        >
                            Manage databases…
                        </MenuItem>
                    </div>
                )}
            </div>

            <div className={styles.sidebarControls}>
                {!isSearching && (
                    <>
                        <div className={styles.filterToggle}>
                            <button
                                className={viewMode === 'az' ? styles.filterBtnActive : styles.filterBtn}
                                onClick={() => setViewMode('az')}
                            >
                                A-Z
                            </button>
                            <button
                                className={viewMode === 'tags' ? styles.filterBtnActive : styles.filterBtn}
                                onClick={() => setViewMode('tags')}
                            >
                                Tags
                            </button>
                        </div>
                        {viewMode === 'tags' && (
                            <button className={styles.newTagBtn} onClick={() => setShowTagManager(true)}>
                                + New Tag
                            </button>
                        )}
                    </>
                )}
            </div>

            <div className={styles.tableList}>
                {/* Search Results View - flat list without groupings */}
                {isSearching ? (
                    <div style={{ padding: '0.5rem 0' }}>
                        {/* Tables */}
                        {filteredTables.length > 0 && (
                            <div style={{ marginBottom: '0.5rem' }}>
                                <div
                                    style={{
                                        padding: '0.25rem 0.5rem',
                                        fontSize: '0.7rem',
                                        textTransform: 'uppercase',
                                        color: 'var(--text-muted)',
                                        fontWeight: 600,
                                    }}
                                >
                                    Tables
                                </div>
                                {filteredTables.map((table) => {
                                    const group = groups.find((g) => g.tables.includes(table));
                                    const tag = group ? group.tag : undefined;
                                    return (
                                        <DraggableTableItem
                                            key={table}
                                            table={table}
                                            onClick={() => onTableClick(table)}
                                            onDoubleClick={() => onTableDoubleClick(table)}
                                            fromTagId={tag ? tag.id : null}
                                            onContextMenu={(e) => handleContextMenu(e, 'table', table)}
                                            style={{ color: 'var(--text-primary)' }}
                                        />
                                    );
                                })}
                            </div>
                        )}
                        {/* Queries */}
                        {filteredQueries.length > 0 && (
                            <div style={{ marginBottom: '0.5rem' }}>
                                <div
                                    style={{
                                        padding: '0.25rem 0.5rem',
                                        fontSize: '0.7rem',
                                        textTransform: 'uppercase',
                                        color: 'var(--text-muted)',
                                        fontWeight: 600,
                                    }}
                                >
                                    Queries
                                </div>
                                {filteredQueries.map((query) => (
                                    <SavedQueryItem
                                        key={query.id}
                                        name={query.name}
                                        onOpen={() => onQueryClick?.(query)}
                                        onRun={() => onRunSavedQuery?.(query)}
                                        onContextMenu={(e) => handleContextMenu(e, 'query', query)}
                                    />
                                ))}
                            </div>
                        )}
                        {/* No results */}
                        {filteredTables.length === 0 && filteredQueries.length === 0 && (
                            <div
                                style={{
                                    padding: '1rem',
                                    textAlign: 'center',
                                    color: 'var(--text-muted)',
                                    fontSize: '0.85rem',
                                }}
                            >
                                No results found for "{searchQuery}"
                            </div>
                        )}
                    </div>
                ) : viewMode === 'az' ? (
                    <>
                        <CollapsibleSection
                            title="Tables"
                            count={filteredTables.length}
                            icon={<Icons.Folder size={14} color="var(--text-secondary)" />}
                            isOpen={expandedSections.has('az-tables')}
                            onToggle={() => toggleSection('az-tables')}
                        >
                            {filteredTables.map((table) => {
                                const group = groups.find((g) => g.tables.includes(table));
                                const tag = group ? group.tag : undefined;
                                return (
                                    <DraggableTableItem
                                        key={table}
                                        table={table}
                                        onClick={() => onTableClick(table)}
                                        onDoubleClick={() => onTableDoubleClick(table)}
                                        fromTagId={tag ? tag.id : null}
                                        tagColor={tag?.color}
                                        tagName={tag?.name}
                                        onContextMenu={(e) => handleContextMenu(e, 'table', table)}
                                        style={{ color: 'var(--text-primary)' }} // Tab names follow the dark/white light/black rule
                                    />
                                );
                            })}
                        </CollapsibleSection>

                        <CollapsibleSection
                            title="Queries"
                            count={savedQueries.length}
                            icon={<Icons.Code2 size={14} color="var(--text-secondary)" />}
                            isOpen={expandedSections.has('az-queries')}
                            onToggle={() => toggleSection('az-queries')}
                        >
                            {savedQueries.length > 0 ? (
                                savedQueries.map((query) => (
                                    <SavedQueryItem
                                        key={query.id}
                                        name={query.name}
                                        onOpen={() => onQueryClick?.(query)}
                                        onRun={() => onRunSavedQuery?.(query)}
                                        onContextMenu={(e) => handleContextMenu(e, 'query', query)}
                                    />
                                ))
                            ) : (
                                <div
                                    style={{
                                        padding: '0.5rem',
                                        color: 'var(--text-muted)',
                                        fontSize: '0.8rem',
                                        fontStyle: 'italic',
                                    }}
                                >
                                    No saved queries
                                </div>
                            )}
                        </CollapsibleSection>
                    </>
                ) : (
                    <DndContext
                        onDragStart={handleDragStart}
                        onDragEnd={handleDragEnd}
                        onDragCancel={handleDragCancel}
                        sensors={sensors}
                        collisionDetection={pointerWithin}
                        modifiers={[restrictTableDragToVerticalAxis]}
                    >
                        {groups.map((g) => (
                            <TagGroup
                                key={g.tag.id}
                                tag={g.tag}
                                tables={g.tables}
                                onTableClick={onTableClick}
                                onTableDoubleClick={onTableDoubleClick}
                                color={g.tag.color}
                                isOpen={expandedSections.has(`tag-${g.tag.id}`)}
                                onToggle={() => toggleSection(`tag-${g.tag.id}`)}
                                onTagContextMenu={(e, tag) => handleContextMenu(e, 'tag', tag)}
                                onTableContextMenu={(e, table) => handleContextMenu(e, 'table', table)}
                            />
                        ))}
                        {/* Untagged Section */}
                        <TagGroup
                            tag={null}
                            tables={untagged}
                            onTableClick={onTableClick}
                            onTableDoubleClick={onTableDoubleClick}
                            isOpen={expandedSections.has('tag-untagged')}
                            onToggle={() => toggleSection('tag-untagged')}
                            onTableContextMenu={(e, table) => handleContextMenu(e, 'table', table)}
                        />
                        <Portal>
                            <DragOverlay adjustScale={false} dropAnimation={null} zIndex={2500}>
                                {activeDragItem ? (
                                    <div
                                        className={`${styles.sidebarItem} ${styles.sidebarDragOverlay}`}
                                        style={{
                                            width: activeDragItem.width,
                                            minWidth: activeDragItem.width,
                                            maxWidth: activeDragItem.width,
                                            height: activeDragItem.height,
                                            minHeight: activeDragItem.height,
                                            maxHeight: activeDragItem.height,
                                        }}
                                    >
                                        <div className={styles.sidebarItemIcon}>
                                            <Icons.Table size={14} style={{ marginRight: '0.5rem', opacity: 0.7 }} />
                                        </div>
                                        <span className={styles.sidebarDragOverlayName}>
                                            {activeDragItem.tableName}
                                        </span>
                                    </div>
                                ) : null}
                            </DragOverlay>
                        </Portal>
                    </DndContext>
                )}
            </div>

            {showTagManager && (
                <Portal>
                    <div
                        style={{
                            position: 'fixed',
                            top: 0,
                            left: 0,
                            right: 0,
                            bottom: 0,
                            backgroundColor: 'rgba(0,0,0,0.5)',
                            display: 'flex',
                            alignItems: 'center',
                            justifyContent: 'center',
                            zIndex: 2000,
                        }}
                    >
                        <div onClick={(e) => e.stopPropagation()}>
                            <TagManager
                                onSuccess={() => {
                                    setShowTagManager(false);
                                    setEditingTag(undefined);
                                    fetchSidebarView(true);
                                }}
                                onCancel={() => {
                                    setShowTagManager(false);
                                    setEditingTag(undefined);
                                }}
                                editTag={editingTag}
                                connection={connection}
                            />
                        </div>
                    </div>
                </Portal>
            )}

            {/* Confirm Modal for Delete Tag */}
            {confirmModal && (
                <ConfirmModal
                    title="Delete Tag"
                    message={`Are you sure you want to delete "${confirmModal.tag.name}"? All tables in this tag will be moved to Untagged.`}
                    confirmText="Delete"
                    onConfirm={confirmDeleteTag}
                    onCancel={() => setConfirmModal(null)}
                />
            )}

            {/* Database Manager Modal */}
            {showDatabaseManager && (
                <Portal>
                    <DatabaseManagementModal
                        isOpen={showDatabaseManager}
                        onClose={() => setShowDatabaseManager(false)}
                        connection={connection}
                        onSuccess={() => {
                            // Refresh sidebar
                            fetchSidebarView(true);
                        }}
                        onDatabaseChange={onSwitchDatabase}
                    />
                </Portal>
            )}

            {/* Global Context Menu */}
            {contextMenu && (
                <ContextMenu x={contextMenu.x} y={contextMenu.y} onClose={() => setContextMenu(null)}>
                    {(() => {
                        // Every item closes the menu after running its action.
                        const run = (action: () => void) => () => {
                            action();
                            setContextMenu(null);
                        };
                        switch (contextMenu.type) {
                            case 'table':
                                return (
                                    <>
                                        <MenuItem
                                            icon={<Icons.FileText size={14} />}
                                            onSelect={run(() => onGetTableSchema?.(contextMenu.data))}
                                        >
                                            Get schema
                                        </MenuItem>
                                        <MenuItem
                                            icon={<Icons.Pencil size={14} />}
                                            onSelect={run(() => onEditTableSchema?.(contextMenu.data))}
                                        >
                                            Edit schema
                                        </MenuItem>
                                        <MenuItem
                                            icon={<Icons.Copy size={14} />}
                                            onSelect={run(() => onDuplicateTable?.(contextMenu.data))}
                                        >
                                            Duplicate table
                                        </MenuItem>
                                        <MenuSeparator />
                                        <MenuItem
                                            danger
                                            icon={<Icons.AlertCircle size={14} />}
                                            onSelect={run(() => onTruncateTable?.(contextMenu.data))}
                                        >
                                            Truncate table
                                        </MenuItem>
                                        <MenuItem
                                            danger
                                            icon={<Icons.Trash2 size={14} />}
                                            onSelect={run(() => onDropTable?.(contextMenu.data))}
                                        >
                                            Drop table
                                        </MenuItem>
                                    </>
                                );
                            case 'tag':
                                return (
                                    <>
                                        <MenuItem
                                            icon={<Icons.Pencil size={14} />}
                                            onSelect={run(() => handleEditTag(contextMenu.data))}
                                        >
                                            Edit tag
                                        </MenuItem>
                                        <MenuItem
                                            danger
                                            icon={<Icons.Trash2 size={14} />}
                                            onSelect={run(() => handleDeleteTag(contextMenu.data))}
                                        >
                                            Delete tag
                                        </MenuItem>
                                    </>
                                );
                            case 'query':
                                return (
                                    <>
                                        <MenuItem
                                            icon={<Icons.Play size={14} />}
                                            onSelect={run(() => onRunSavedQuery?.(contextMenu.data))}
                                        >
                                            Run query
                                        </MenuItem>
                                        <MenuItem
                                            icon={<Icons.Code2 size={14} />}
                                            onSelect={run(() => onQueryClick?.(contextMenu.data))}
                                        >
                                            Open in editor
                                        </MenuItem>
                                        <MenuSeparator />
                                        <MenuItem
                                            danger
                                            icon={<Icons.Trash2 size={14} />}
                                            onSelect={run(() => onDeleteQuery?.(contextMenu.data.id))}
                                        >
                                            Delete query
                                        </MenuItem>
                                    </>
                                );
                            default:
                                return null;
                        }
                    })()}
                </ContextMenu>
            )}
        </div>
    );
};
