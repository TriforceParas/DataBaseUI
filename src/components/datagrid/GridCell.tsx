import React, { useRef } from 'react';
import styles from '../../styles/MainLayout.module.css';
import gridStyles from '../../styles/DataGrid.module.css';
import { type PendingChange } from '../../types/index';
import { CellEditor } from './CellEditor';

interface GridCellProps {
    rowIndex: number;
    colIndex: number;
    columnName: string;
    value: string;

    // State
    isSelected: boolean;
    isEditing: boolean;
    isActive: boolean;
    pendingUpdate?: PendingChange;

    // Actions
    onMouseDown: (e: React.MouseEvent) => void;
    onMouseEnter: () => void;
    onDoubleClick: () => void;
    onContextMenu: (e: React.MouseEvent) => void;

    // Editing
    editValue: string;
    setEditValue: (val: string) => void;
    onSaveEdit: () => void;
    onCancelEdit: () => void;
}

export const GridCell: React.FC<GridCellProps> = ({
    value,
    isSelected,
    isEditing,
    isActive,
    pendingUpdate,
    onMouseDown,
    onMouseEnter,
    onDoubleClick,
    onContextMenu,
    editValue,
    setEditValue,
    onSaveEdit,
    onCancelEdit,
}) => {
    const displayValue = pendingUpdate ? pendingUpdate.newValue : value;
    const content =
        displayValue === null || displayValue === undefined
            ? 'NULL'
            : typeof displayValue === 'object'
              ? JSON.stringify(displayValue)
              : String(displayValue);

    const cellRef = useRef<HTMLTableCellElement>(null);

    return (
        <td
            ref={cellRef}
            onMouseDown={onMouseDown}
            onMouseEnter={onMouseEnter}
            onDoubleClick={onDoubleClick}
            onContextMenu={onContextMenu}
            className={[
                gridStyles.td,
                isEditing ? gridStyles.tdEditing : '',
                displayValue === null ? gridStyles.tdNull : '',
                isSelected ? styles.cellSelected : '',
                isActive ? styles.cellActive : '',
            ].join(' ')}
            style={pendingUpdate ? { backgroundColor: 'rgba(255, 230, 0, 0.2)' } : undefined}
            title={isEditing ? '' : content}
        >
            {isEditing ? (
                <>
                    {/* Keeps the cell's size while the floating editor is open. */}
                    <span style={{ visibility: 'hidden' }}>{content}</span>
                    <CellEditor
                        anchor={cellRef}
                        value={editValue}
                        onChange={setEditValue}
                        onSave={onSaveEdit}
                        onCancel={onCancelEdit}
                    />
                </>
            ) : (
                content
            )}
        </td>
    );
};
