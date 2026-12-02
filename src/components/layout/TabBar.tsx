import React from 'react';
import {
    DndContext,
    closestCenter,
    KeyboardSensor,
    PointerSensor,
    useSensor,
    useSensors,
    type DragEndEvent,
    type Modifier,
} from '@dnd-kit/core';
import {
    SortableContext,
    sortableKeyboardCoordinates,
    horizontalListSortingStrategy,
    useSortable,
} from '@dnd-kit/sortable';
import { CSS } from '@dnd-kit/utilities';
import { Icons } from '../../assets/icons';

import styles from '../../styles/MainLayout.module.css';
import { type Tag, type TableTag, type TabItem } from '../../types/index';

// Tab Interface moved to types.ts

interface TabBarProps {
    tabs: TabItem[];
    activeTabId: string;
    onTabClick: (id: string) => void;
    onTabClose: (event: React.MouseEvent, id: string) => void;
    onTabDoubleClick: (id: string) => void;
    onDragEnd: (event: DragEndEvent) => void;
    tags: Tag[];
    tableTags: TableTag[];
    currentDatabaseName?: string;
}

const restrictToHorizontalAxis: Modifier = ({ transform }) => {
    return {
        ...transform,
        y: 0,
    };
};

const TabIcon = ({ tab, color }: { tab: TabItem; color?: string }) => {
    // Icons follow the theme-aware colors (white in dark, black in light)
    // Use passed color if available (e.g. from tag)
    const iconColor = color || 'var(--text-primary)';

    if (tab.type === 'query') return <Icons.Code2 size={14} color={iconColor} style={{ flexShrink: 0 }} />;
    if (tab.type === 'table') return <Icons.Table size={14} color={iconColor} style={{ flexShrink: 0 }} />;
    if (tab.type === 'logs') return <Icons.Activity size={14} color={iconColor} style={{ flexShrink: 0 }} />;
    if (tab.type === 'create-table') return <Icons.Plus size={14} color={iconColor} style={{ flexShrink: 0 }} />;
    if ((tab.type as string) === 'schema-diagram')
        return <Icons.Schema size={14} color={iconColor} style={{ flexShrink: 0 }} />;
    return <Icons.Table size={14} color={iconColor} style={{ flexShrink: 0 }} />;
};

function SortableTab({
    tab,
    isActive,
    onClick,
    onClose,
    onDoubleClick,
    color,
}: {
    tab: TabItem;
    isActive: boolean;
    onClick: () => void;
    onClose: (event: React.MouseEvent, id: string) => void;
    onDoubleClick?: () => void;
    color?: string;
}) {
    const { attributes, listeners, setNodeRef, transform, transition, isDragging } = useSortable({ id: tab.id });
    const dragTransform = transform
        ? {
              ...transform,
              scaleX: 1,
              scaleY: 1,
          }
        : null;

    return (
        <div
            ref={setNodeRef}
            className={isActive ? `${styles.tab} ${styles.active}` : styles.tab}
            style={{
                transform: CSS.Transform.toString(dragTransform),
                transition,
                opacity: isDragging ? 0.82 : 1,
            }}
            {...attributes}
            {...listeners}
            role="tab"
            aria-selected={isActive}
            onMouseDown={(e) => {
                if (e.button === 1) {
                    e.preventDefault();
                }
                listeners?.onMouseDown?.(e);
            }}
            onClick={onClick}
            onDoubleClick={onDoubleClick}
            onAuxClick={(e) => {
                // Middle-click (button 1) closes the tab
                if (e.button === 1) {
                    e.preventDefault();
                    onClose(e, tab.id);
                }
            }}
        >
            <TabIcon tab={tab} color={color} />
            <span className={tab.isPreview ? `${styles.tabTitle} ${styles.tabPreview}` : styles.tabTitle}>
                {tab.title}
            </span>
            <button
                type="button"
                className={styles.tabCloseBtn}
                aria-label={`Close ${tab.title}`}
                onClick={(e) => onClose(e, tab.id)}
                // The tab itself is draggable; keep the close button from starting a drag.
                onPointerDown={(e) => e.stopPropagation()}
            >
                <Icons.X size={12} />
            </button>
        </div>
    );
}

export const TabBar: React.FC<TabBarProps> = ({
    tabs,
    activeTabId,
    onTabClick,
    onTabClose,
    onTabDoubleClick,
    onDragEnd,
    tags,
    tableTags,
    currentDatabaseName,
}) => {
    const sensors = useSensors(
        useSensor(PointerSensor, { activationConstraint: { distance: 5 } }),
        useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates })
    );

    return (
        <div className={styles.tabBar}>
            <DndContext
                sensors={sensors}
                collisionDetection={closestCenter}
                onDragEnd={onDragEnd}
                modifiers={[restrictToHorizontalAxis]}
            >
                <SortableContext items={tabs.map((t) => t.id)} strategy={horizontalListSortingStrategy}>
                    <div
                        className={styles.tabsContainer}
                        role="tablist"
                        onWheel={(e) => {
                            if (e.deltaY !== 0) {
                                e.currentTarget.scrollLeft += e.deltaY;
                            }
                        }}
                    >
                        {tabs.map((tab) => {
                            let color: string | undefined;
                            if (tab.type === 'table') {
                                // Match by both table name and database name if available
                                const tabDb = tab.databaseName || currentDatabaseName;
                                const tt = tableTags.find(
                                    (t) => t.table_name === tab.title && (tabDb ? t.database_name === tabDb : true)
                                );
                                const tag = tt ? tags.find((t) => t.id === tt.tag_id) : undefined;
                                color = tag ? tag.color : 'var(--text-primary)';
                            }
                            return (
                                <SortableTab
                                    key={tab.id}
                                    tab={tab}
                                    isActive={activeTabId === tab.id}
                                    onClick={() => onTabClick(tab.id)}
                                    onClose={onTabClose}
                                    onDoubleClick={() => onTabDoubleClick(tab.id)}
                                    color={color}
                                />
                            );
                        })}
                    </div>
                </SortableContext>
            </DndContext>
        </div>
    );
};
