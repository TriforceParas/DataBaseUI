import React, { useCallback, useEffect, useRef, useState } from 'react';
import { useDraggable, useDroppable } from '@dnd-kit/core';
import { Icons } from '../../assets/icons';
import { type Tag } from '../../types';
import styles from '../../styles/MainLayout.module.css';

interface DraggableTableItemProps {
    table: string;
    onClick: () => void;
    fromTagId?: number | null;
    onContextMenu: (event: React.MouseEvent) => void;
    style?: React.CSSProperties;
    tagColor?: string;
    tagName?: string;
}

export const DraggableTableItem = ({
    table,
    onClick,
    fromTagId,
    onContextMenu,
    style,
    tagColor,
    tagName,
}: DraggableTableItemProps) => {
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
            className={`${styles.sidebarItem} ${isDragging ? styles.sidebarItemActive : ''}`}
            onClick={onClick}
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

interface SavedItemProps {
    name: string;
    icon: React.ReactNode;
    onClick: () => void;
    onContextMenu: (event: React.MouseEvent) => void;
}

export const SavedItemWithContextMenu = ({ name, icon, onClick, onContextMenu }: SavedItemProps) => (
    <div
        onClick={onClick}
        onContextMenu={onContextMenu}
        className={styles.sidebarItem}
        style={{ paddingLeft: '0.8rem' }}
    >
        {icon}
        <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{name}</span>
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
            <div
                onClick={onToggle}
                style={{
                    padding: '0.4rem 0.5rem',
                    fontSize: '0.85rem',
                    fontWeight: 500,
                    color: 'var(--text-primary)',
                    display: 'flex',
                    alignItems: 'center',
                    cursor: 'pointer',
                    userSelect: 'none',
                    ...headerStyle,
                }}
            >
                {isOpen ? (
                    <Icons.ChevronDown size={14} style={{ marginRight: '0.5rem', opacity: 0.7 }} />
                ) : (
                    <Icons.ChevronRight size={14} style={{ marginRight: '0.5rem', opacity: 0.7 }} />
                )}
                {icon && <span style={{ marginRight: '0.5rem', display: 'flex' }}>{icon}</span>}
                <span style={{ flex: 1, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                    {title}
                </span>
                {count !== undefined && (
                    <span style={{ marginLeft: 'auto', opacity: 0.5, fontSize: '0.75rem' }}>{count}</span>
                )}
            </div>
            {isOpen && <div style={{ marginLeft: '1rem', paddingLeft: '0.5rem' }}>{children}</div>}
        </div>
    );
};

interface TagGroupProps {
    tag: Tag | null;
    tables: string[];
    onTableClick: (table: string) => void;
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
