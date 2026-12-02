import React from 'react';
import { type PendingChange } from '../../types/index';
import styles from '../../styles/MainLayout.module.css';
import gridStyles from '../../styles/DataGrid.module.css';
import { GridCell } from './GridCell';

interface GridRowProps {
    rowIndex: number;
    columns: string[];
    row: string[];
    isSelected: boolean;
    isHighlighted: boolean;
    pendingDelete: boolean;
    isInsert: boolean;
    pendingChanges: PendingChange[];
    selectedCells: Set<string>;
    editingCell: { r: number; c: number } | null;
    lastSelected: { r: number; c: number } | null;
    editValue: string;

    onSelectRow: (idx: number) => void;
    onCellMouseDown: (e: React.MouseEvent, r: number, c: number) => void;
    onCellMouseEnter: (r: number, c: number) => void;
    onCellDoubleClick: (r: number, c: number) => void;
    onCellContextMenu: (e: React.MouseEvent, r: number, c: number) => void;
    onSetEditValue: (val: string) => void;
    onSaveEdit: () => void;
    onCancelEdit: () => void;
    rowRef: (el: HTMLTableRowElement | null) => void;
}

export const GridRow: React.FC<GridRowProps> = ({
    rowIndex,
    columns,
    row,
    isSelected,
    isHighlighted,
    pendingDelete,
    isInsert,
    pendingChanges,
    selectedCells,
    editingCell,
    lastSelected,
    editValue,
    onSelectRow,
    onCellMouseDown,
    onCellMouseEnter,
    onCellDoubleClick,
    onCellContextMenu,
    onSetEditValue,
    onSaveEdit,
    onCancelEdit,
    rowRef,
}) => {
    const getCellId = (r: number, c: number) => `${r}:${c}`;

    const rowBg = pendingDelete ? 'rgba(255, 77, 77, 0.15)' : isInsert ? 'rgba(255, 230, 0, 0.15)' : undefined;

    return (
        <tr
            style={{ backgroundColor: rowBg }}
            ref={rowRef}
            className={[
                gridStyles.row,
                isSelected ? gridStyles.rowSelected : '',
                isHighlighted ? styles.highlightRow : '',
            ].join(' ')}
        >
            {/* Row Checkbox */}
            <td className={gridStyles.checkCell}>
                <input
                    type="checkbox"
                    aria-label={`Select row ${rowIndex + 1}`}
                    checked={isSelected}
                    onChange={() => onSelectRow(rowIndex)}
                />
            </td>

            {/* Cells */}
            {row.map((cell, cIdx) => {
                const colName = columns[cIdx];
                const pendingUpdate = pendingChanges.find(
                    (c) => c.type === 'UPDATE' && c.rowIndex === rowIndex && c.column === colName
                );

                const isCellSelected = selectedCells.has(getCellId(rowIndex, cIdx));
                const isEditing = editingCell?.r === rowIndex && editingCell?.c === cIdx;
                const isCellLastSelected = lastSelected?.r === rowIndex && lastSelected?.c === cIdx;
                const isActive = isEditing || (isCellSelected && isCellLastSelected);

                return (
                    <GridCell
                        key={cIdx}
                        rowIndex={rowIndex}
                        colIndex={cIdx}
                        columnName={colName}
                        value={cell}
                        isSelected={isCellSelected}
                        isEditing={isEditing}
                        isActive={isActive}
                        pendingUpdate={pendingUpdate}

                        onMouseDown={(e) => onCellMouseDown(e, rowIndex, cIdx)}
                        onMouseEnter={() => onCellMouseEnter(rowIndex, cIdx)}
                        onDoubleClick={() => onCellDoubleClick(rowIndex, cIdx)}
                        onContextMenu={(e) => onCellContextMenu(e, rowIndex, cIdx)}

                        editValue={editValue}
                        setEditValue={onSetEditValue}
                        onSaveEdit={onSaveEdit}
                        onCancelEdit={onCancelEdit}
                    />
                );
            })}
        </tr>
    );
};
