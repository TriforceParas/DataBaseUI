import React from 'react';
import { Icons } from '../../assets/icons';
import { type PendingChange } from '../../types/index';
import { ContextMenu as MenuPanel } from '../common/ContextMenu';
import { MenuItem, MenuSeparator } from '../common/Menu';

interface GridContextMenuProps {
    x: number;
    y: number;
    rowIndex: number;
    selectedIndices: Set<number>;
    pendingChanges: PendingChange[];
    isInsertRow: boolean;
    onCopy: () => void;
    /** Present only when the grid is editable (table tabs, not query results). */
    onEdit?: () => void;
    onToggleRowSelection: () => void;
    onDeleteRow?: () => void;
    onRecoverRow?: () => void;
    onClose: () => void;
}

/** Right-click menu for a data-grid cell. Only offers actions the grid actually supports. */
export const ContextMenu: React.FC<GridContextMenuProps> = ({
    x,
    y,
    rowIndex,
    selectedIndices,
    pendingChanges,
    isInsertRow,
    onCopy,
    onEdit,
    onToggleRowSelection,
    onDeleteRow,
    onRecoverRow,
    onClose,
}) => {
    const run = (action: () => void) => () => {
        action();
        onClose();
    };
    const isPendingDelete = pendingChanges.some((c) => c.type === 'DELETE' && c.rowIndex === rowIndex);
    const isMac = navigator.platform.toLowerCase().includes('mac');

    return (
        <MenuPanel x={x} y={y} onClose={onClose} aria-label="Cell actions">
            <MenuItem icon={<Icons.Copy size={14} />} hint={isMac ? '⌘C' : 'Ctrl+C'} onSelect={run(onCopy)}>
                Copy
            </MenuItem>
            {onEdit && (
                <MenuItem icon={<Icons.Pencil size={14} />} hint="Enter" onSelect={run(onEdit)}>
                    Edit cell
                </MenuItem>
            )}
            <MenuItem icon={<Icons.MousePointer size={14} />} onSelect={run(onToggleRowSelection)}>
                {selectedIndices.has(rowIndex) ? 'Deselect row' : 'Select row'}
            </MenuItem>
            {isPendingDelete && onRecoverRow ? (
                <>
                    <MenuSeparator />
                    <MenuItem icon={<Icons.RefreshCw size={14} />} onSelect={run(onRecoverRow)}>
                        Restore row
                    </MenuItem>
                </>
            ) : (
                onDeleteRow && (
                    <>
                        <MenuSeparator />
                        <MenuItem danger icon={<Icons.Trash2 size={14} />} onSelect={run(onDeleteRow)}>
                            {isInsertRow ? 'Remove new row' : 'Delete row'}
                        </MenuItem>
                    </>
                )
            )}
        </MenuPanel>
    );
};
