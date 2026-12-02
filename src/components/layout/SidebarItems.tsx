import React, { useCallback, useEffect, useRef, useState } from 'react';
import { useDraggable, useDroppable } from '@dnd-kit/core';
import { Icons } from '../../assets/icons';
import { type Tag } from '../../types';
import styles from '../../styles/MainLayout.module.css';
import { useActiveTableName } from '../../features/workspace/WorkspaceContext';

interface DraggableTableItemProps {
    table: string;
    onClick: () => void;
    onDoubleClick: () => void;
    fromTagId?: number | null;
    onContextMenu: (event: React.MouseEvent) => void;
    style?: React.CSSProperties;
    tagColor?: string;
    tagName?: string;
    /** The table shown in the active tab. */
    isCurrent?: boolean;
}

export const DraggableTableItem = ({
    table,
    onClick,
    onDoubleClick,
    fromTagId,
    onContextMenu,
    style,
    tagColor,
    tagName,
    isCurrent,
}: DraggableTableItemProps) => {
    const activeTable = useActiveTableName();
    const current = isCurrent ?? activeTable === table;
    const nameRef = useRef<HTMLSpanElement>(null);
    const [isNameHovered, setIsNameHovered] = useState(false);
    const marqueeFrameRef = useRef<number | null>(null);
    const marqueeDirectionRef = useRef<1 | -1>(1);
    const marqueePreviousTimeRef = useRef(0);
    const marqueePauseUntilRef = useRef(0);
    const marqueePositionRef = useRef(0);
    const { attributes, listeners, setNodeRef, isDragging } = useDraggable({
        id: `table-${table}`,
        data: { tableName: table, fromTagId },
    });

    const stopNameMarquee = useCallback((resetPosition: boolean) => {
        if (marqueeFrameRef.current !== null) {
            cancelAnimationFrame(marqueeFrameRef.current);
            marqueeFrameRef.current = null;
        }
        marqueePreviousTimeRef.current = 0;
        marqueeDirectionRef.current = 1;

        const name = nameRef.current;
        if (name && resetPosition) {
            marqueePositionRef.current = 0;
            name.scrollLeft = 0;
        }
    }, []);

    const startNameMarquee = useCallback(() => {
        const name = nameRef.current;
        if (!name || name.scrollWidth <= name.clientWidth) return;

        stopNameMarquee(false);
        marqueePositionRef.current = name.scrollLeft;
        marqueePauseUntilRef.current = performance.now() + 450;

        const animate = (timestamp: number) => {
            const currentName = nameRef.current;
            if (!currentName) return;

            if (timestamp < marqueePauseUntilRef.current) {
                marqueePreviousTimeRef.current = timestamp;
                marqueeFrameRef.current = requestAnimationFrame(animate);
                return;
            }

            const previousTime = marqueePreviousTimeRef.current || timestamp;
            const elapsedSeconds = Math.min(0.05, (timestamp - previousTime) / 1000);
            marqueePreviousTimeRef.current = timestamp;
            const maximumScroll = Math.max(0, currentName.scrollWidth - currentName.clientWidth);
            marqueePositionRef.current += marqueeDirectionRef.current * 30 * elapsedSeconds;

            if (marqueePositionRef.current >= maximumScroll) {
                marqueePositionRef.current = maximumScroll;
                marqueeDirectionRef.current = -1;
                marqueePauseUntilRef.current = timestamp + 650;
            } else if (marqueePositionRef.current <= 0) {
                marqueePositionRef.current = 0;
                marqueeDirectionRef.current = 1;
                marqueePauseUntilRef.current = timestamp + 650;
            }
            currentName.scrollLeft = marqueePositionRef.current;
            marqueeFrameRef.current = requestAnimationFrame(animate);
        };

        marqueeFrameRef.current = requestAnimationFrame(animate);
    }, [stopNameMarquee]);

    useEffect(() => () => stopNameMarquee(false), [stopNameMarquee]);

    const handleNameMouseEnter = () => {
        setIsNameHovered(true);
        marqueeFrameRef.current = requestAnimationFrame(startNameMarquee);
    };

    const handleNameMouseLeave = () => {
        setIsNameHovered(false);
        stopNameMarquee(true);
    };

    return (
        <div
            ref={setNodeRef}
            style={{ ...style, opacity: isDragging ? 0.3 : 1 }}
            {...listeners}
            {...attributes}
            className={`${styles.sidebarItem} ${isDragging ? styles.sidebarItemActive : ''} ${current ? styles.sidebarItemCurrent : ''}`}
            aria-current={current ? 'page' : undefined}
            onClick={onClick}
            onDoubleClick={onDoubleClick}
            onContextMenu={onContextMenu}
        >
            <div title={tagName} className={styles.sidebarItemIcon}>
                <Icons.Table
                    size={14}
                    color={tagColor}
                    style={{ marginRight: '0.5rem', opacity: tagColor ? 1 : 0.7 }}
                />
            </div>
            <span
                ref={nameRef}
                className={`${styles.sidebarItemName} ${isNameHovered ? styles.sidebarItemNameMarquee : ''}`}
                title={table}
                onMouseEnter={handleNameMouseEnter}
                onMouseLeave={handleNameMouseLeave}
            >
                {isNameHovered ? <span className={styles.sidebarItemNameText}>{table}</span> : table}
            </span>
        </div>
    );
};

interface SavedQueryItemProps {
    name: string;
    /** Opens the query in an editor tab. */
    onOpen: () => void;
    /** Opens the query and runs it straight away. */
    onRun: () => void;
    onContextMenu: (event: React.MouseEvent) => void;
}

/** A saved query in the sidebar: click to open, hover for a run button. */
export const SavedQueryItem = ({ name, onOpen, onRun, onContextMenu }: SavedQueryItemProps) => (
    <div onClick={onOpen} onContextMenu={onContextMenu} className={`${styles.sidebarItem} ${styles.savedQueryItem}`}>
        <Icons.Code2 size={14} color="#8b5cf6" style={{ flexShrink: 0 }} />
        <span className={styles.savedQueryName} title={name}>
            {name}
        </span>
        <button
            type="button"
            className={styles.runQueryBtn}
            title={`Run “${name}”`}
            aria-label={`Run ${name}`}
            onClick={(event) => {
                event.stopPropagation();
                onRun();
            }}
        >
            <Icons.Play size={12} />
        </button>
    </div>
);

interface CollapsibleSectionProps {
    title: string;
    count?: number;
    children: React.ReactNode;
    icon?: React.ReactNode;
    isOpen: boolean;
    onToggle: () => void;
    headerStyle?: React.CSSProperties;
    droppableId?: string;
}

export const CollapsibleSection = ({
    title,
    count,
    children,
    icon,
    isOpen,
    onToggle,
    headerStyle,
    droppableId,
}: CollapsibleSectionProps) => {
    const { setNodeRef, isOver } = useDroppable({
        id: droppableId || 'section-default',
        data: { tagId: null },
    });

    return (
        <div
            ref={droppableId ? setNodeRef : null}
            style={{
                marginBottom: '0.2rem',
                backgroundColor: isOver ? 'rgba(255,255,255,0.05)' : 'transparent',
                borderRadius: '4px',
            }}
        >
            <div onClick={onToggle} className={styles.sectionHeader} style={headerStyle}>
                {isOpen ? <Icons.ChevronDown size={13} /> : <Icons.ChevronRight size={13} />}
                {icon && <span className={styles.sectionIcon}>{icon}</span>}
                <span className={styles.sectionTitle}>{title}</span>
                {count !== undefined && <span className={styles.sectionCount}>{count}</span>}
            </div>
            {isOpen && <div className={styles.sectionBody}>{children}</div>}
        </div>
    );
};

interface TagGroupProps {
    tag: Tag | null;
    tables: string[];
    onTableClick: (table: string) => void;
    onTableDoubleClick: (table: string) => void;
    color?: string;
    isOpen: boolean;
    onToggle: () => void;
    onTagContextMenu?: (event: React.MouseEvent, tag: Tag) => void;
    onTableContextMenu: (event: React.MouseEvent, table: string, tagId?: number) => void;
}

export const TagGroup = ({
    tag,
    tables,
    onTableClick,
    onTableDoubleClick,
    color,
    isOpen,
    onToggle,
    onTagContextMenu,
    onTableContextMenu,
}: TagGroupProps) => {
    const { setNodeRef, isOver } = useDroppable({
        id: tag ? `tag-${tag.id}` : 'tag-untagged',
        data: { tagId: tag ? tag.id : null },
    });

    return (
        <div
            ref={setNodeRef}
            style={{
                marginBottom: '0.5rem',
                backgroundColor: isOver ? 'var(--bg-tertiary)' : 'transparent',
                borderRadius: '4px',
                border: isOver ? '1px solid var(--border-color)' : '1px solid transparent',
            }}
        >
            <div
                onClick={onToggle}
                onContextMenu={(event) => tag && onTagContextMenu?.(event, tag)}
                style={{
                    padding: '0.4rem 0.5rem',
                    fontSize: '0.85rem',
                    fontWeight: 500,
                    color: 'var(--text-primary)',
                    display: 'flex',
                    alignItems: 'center',
                    cursor: 'pointer',
                    userSelect: 'none',
                }}
            >
                {isOpen ? (
                    <Icons.ChevronDown size={14} style={{ marginRight: '0.5rem', opacity: 0.7 }} />
                ) : (
                    <Icons.ChevronRight size={14} style={{ marginRight: '0.5rem', opacity: 0.7 }} />
                )}
                <div
                    style={{
                        width: 10,
                        height: 10,
                        borderRadius: '50%',
                        backgroundColor: color || '#64748b',
                        marginRight: '0.6rem',
                    }}
                />
                <span style={{ flex: 1 }}>{tag ? tag.name : 'Untagged Tables'}</span>
                <span style={{ marginLeft: 'auto', opacity: 0.5, fontSize: '0.75rem' }}>{tables.length}</span>
            </div>

            {isOpen && (
                <div style={{ paddingLeft: '0.5rem' }}>
                    {tables.map((table) => (
                        <DraggableTableItem
                            key={table}
                            table={table}
                            onClick={() => onTableClick(table)}
                            onDoubleClick={() => onTableDoubleClick(table)}
                            fromTagId={tag ? tag.id : null}
                            onContextMenu={(event) => onTableContextMenu(event, table, tag?.id)}
                        />
                    ))}
                    {tables.length === 0 && (
                        <div
                            style={{
                                padding: '0.5rem',
                                color: 'var(--text-muted)',
                                fontSize: '0.8rem',
                                fontStyle: 'italic',
                            }}
                        >
                            Empty
                        </div>
                    )}
                </div>
            )}
        </div>
    );
};
