import React from 'react';
import { Icons } from '../../assets/icons';
import gridStyles from '../../styles/DataGrid.module.css';

interface GridHeaderProps {
    columns: string[];
    primaryKeys: Set<string>;
    foreignKeys?: Set<string>;
    onSort?: (column: string) => void;

    // Select All Checkbox
    allSelected: boolean;
    indeterminate: boolean;
    onToggleAll: (checked: boolean) => void;
}

export const GridHeader: React.FC<GridHeaderProps> = ({
    columns,
    primaryKeys,
    foreignKeys = new Set(),
    onSort,
    allSelected,
    indeterminate,
    onToggleAll,
}) => {
    return (
        <thead>
            <tr>
                <th className={gridStyles.checkHeader}>
                    <input
                        type="checkbox"
                        aria-label="Select all rows"
                        checked={allSelected}
                        ref={(input) => {
                            if (input) input.indeterminate = indeterminate;
                        }}
                        onChange={(e) => onToggleAll(e.target.checked)}
                    />
                </th>
                {columns.map((col, idx) => (
                    <th
                        key={idx}
                        className={gridStyles.th}
                        onClick={() => onSort && onSort(col)}
                        style={{ cursor: onSort ? 'pointer' : 'default' }}
                    >
                        <div className={gridStyles.thInner}>
                            <span className={gridStyles.thLabel}>
                                {col}
                                {primaryKeys.has(col) && (
                                    <Icons.Key size={12} className={gridStyles.pkIcon} aria-label="primary key" />
                                )}
                                {foreignKeys.has(col) && (
                                    <Icons.Link size={12} className={gridStyles.fkIcon} aria-label="foreign key" />
                                )}
                            </span>
                            {onSort && (
                                <span className={gridStyles.sortIcon} aria-hidden="true">
                                    <Icons.ChevronUp size={8} />
                                    <Icons.ChevronDown size={8} />
                                </span>
                            )}
                        </div>
                    </th>
                ))}
            </tr>
        </thead>
    );
};
