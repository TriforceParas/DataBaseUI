import React, { useState, useRef } from 'react';
import { RefreshIcon } from '../common/RefreshIcon';
import { useBusyAction } from '../../hooks/useBusyAction';
import { Icons } from '../../assets/icons';
import styles from '../../styles/MainLayout.module.css';
import { DataGrid } from '../datagrid/DataGrid';
import {
    type Tab,
    type TableDataState,
    type PendingChange,
    type PaginationState,
    type ColumnSchema,
    type DbType,
} from '../../types/index';
import { FilterModal } from '../modals/FilterModal';
import { MenuButton } from '../common/MenuButton';
import { countEnabledConditions } from '../../features/filters/filterModel';
import { type FilterGroup } from '../../types';

interface TableTabViewProps {
    activeTab: Tab;
    results: Record<string, TableDataState>;
    selectedIndices: Set<number>;
    setSelectedIndices: (action: Set<number> | ((prev: Set<number>) => Set<number>)) => void;
    paginationMap: Record<string, PaginationState>;
    pendingChanges: Record<string, PendingChange[]>;
    highlightRowIndex: number | null;
    tableSchemas: Record<string, ColumnSchema[]>;

    // Filter State
    filters: FilterGroup;
    onFiltersChange: (filters: FilterGroup) => void;
    dbType: DbType;
    rowLimit: number;

    // Actions
    onInsertRow: () => void;
    onRefresh: () => void | Promise<void>;
    onDeleteRows: () => void;
    onCopy: (format: 'CSV' | 'JSON') => void;
    onExport: (format: 'CSV' | 'JSON') => void;
    onPageChange: (page: number) => void;
    onPageSizeChange: (size: number) => void;
    onSort: (col: string) => void;
    onCellEdit: (rowIndex: number, column: string, value: string | null) => void;
    onRowDelete: (rowIndex: number) => void;
    onRecoverRow: (rowIndex: number) => void;
}

export const TableTabView: React.FC<TableTabViewProps> = ({
    activeTab,
    results,
    selectedIndices,
    setSelectedIndices,
    paginationMap,
    pendingChanges,
    highlightRowIndex,
    tableSchemas,
    filters,
    onFiltersChange,
    dbType,
    rowLimit,
    onInsertRow,
    onRefresh,
    onDeleteRows,
    onCopy,
    onExport,
    onPageChange,
    onPageSizeChange,
    onSort,
    onCellEdit,
    onRowDelete,
    onRecoverRow,
}) => {
    const refresh = useBusyAction(onRefresh);
    const defaultPageSize = Math.min(200, rowLimit);
    const pag = paginationMap[activeTab.id] || { page: 1, pageSize: defaultPageSize, total: 0 };
    const totalPages = Math.ceil(pag.total / pag.pageSize) || 1;
    const allRowsPageSize = Math.max(1, rowLimit);
    const rowCountOptions: Array<number | 'All'> = [200, 500, 1000, 5000, 'All'];
    const allRowsSelected = pag.pageSize === allRowsPageSize && allRowsPageSize > 5000;
    const [showFilterModal, setShowFilterModal] = useState(false);
    const filterButtonRef = useRef<HTMLButtonElement>(null);

    // Get columns for filter modal
    const columns = results[activeTab.id]?.data?.columns || tableSchemas[activeTab.title]?.map((c) => c.name) || [];

    const activeFilterCount = countEnabledConditions(filters);

    return (
        <>
            <div className={styles.tableToolbar}>
                <button
                    className={styles.secondaryBtn}
                    onClick={() => void refresh.run()}
                    title="Reload rows"
                    aria-busy={refresh.busy}
                >
                    <RefreshIcon spinning={refresh.busy} /> Refresh
                </button>
                <button
                    ref={filterButtonRef}
                    className={`${styles.secondaryBtn} ${activeFilterCount > 0 || showFilterModal ? styles.btnActive : ''}`}
                    title="Filter rows"
                    onClick={() => setShowFilterModal(!showFilterModal)}
                >
                    <Icons.Filter size={14} /> Filter
                    {activeFilterCount > 0 && <span className={styles.btnBadge}>{activeFilterCount}</span>}
                </button>
                <button className={styles.primaryBtn} onClick={onInsertRow} title="Add a new row">
                    <Icons.Plus size={14} /> Add row
                </button>

                {selectedIndices.size > 0 && (
                    <>
                        <span className={styles.verticalDivider} />
                        <button className={`${styles.secondaryBtn} ${styles.dangerBtn}`} onClick={onDeleteRows}>
                            <Icons.Trash2 size={14} /> Delete ({selectedIndices.size})
                        </button>

                        <MenuButton
                            label={
                                <>
                                    <Icons.Copy size={14} /> Copy
                                </>
                            }
                            buttonClassName={styles.secondaryBtn}
                            items={[
                                { label: 'As CSV', onSelect: () => onCopy('CSV') },
                                { label: 'As JSON', onSelect: () => onCopy('JSON') },
                            ]}
                        />
                        <MenuButton
                            label={
                                <>
                                    <Icons.Download size={14} /> Export
                                </>
                            }
                            buttonClassName={styles.secondaryBtn}
                            items={[
                                { label: 'As CSV', onSelect: () => onExport('CSV') },
                                { label: 'As JSON', onSelect: () => onExport('JSON') },
                            ]}
                        />
                    </>
                )}

                <div
                    style={{
                        marginLeft: 'auto',
                        display: 'flex',
                        alignItems: 'center',
                        gap: '0.75rem',
                        fontSize: '0.8rem',
                        color: 'var(--text-secondary)',
                        fontVariantNumeric: 'tabular-nums',
                    }}
                >
                    <div style={{ display: 'flex', alignItems: 'center', gap: '0.25rem' }}>
                        <button
                            className={styles.iconBtn}
                            disabled={pag.page <= 1}
                            onClick={() => onPageChange(pag.page - 1)}
                            style={{ opacity: pag.page <= 1 ? 0.3 : 1 }}
                        >
                            <Icons.ChevronLeft size={16} />
                        </button>
                        <span style={{ minWidth: '64px', textAlign: 'center' }}>
                            Page {pag.page} of {totalPages}
                        </span>
                        <button
                            className={styles.iconBtn}
                            disabled={pag.page >= totalPages}
                            onClick={() => onPageChange(pag.page + 1)}
                            style={{ opacity: pag.page >= totalPages ? 0.3 : 1 }}
                        >
                            <Icons.ChevronRight size={16} />
                        </button>
                    </div>

                    <MenuButton
                        label={
                            allRowsSelected
                                ? `All rows (max ${allRowsPageSize.toLocaleString()})`
                                : `${pag.pageSize.toLocaleString()} rows`
                        }
                        buttonClassName={styles.secondaryBtn}
                        align="right"
                        items={rowCountOptions.map((size) => {
                            const value = size === 'All' ? allRowsPageSize : size;
                            const unavailable = size !== 'All' && value > rowLimit;
                            return {
                                label:
                                    size === 'All'
                                        ? `All (max ${allRowsPageSize.toLocaleString()})`
                                        : size.toLocaleString(),
                                selected: pag.pageSize === value,
                                disabled: unavailable,
                                title: unavailable ? 'Exceeds this connection’s row budget' : undefined,
                                onSelect: () => onPageSizeChange(value),
                            };
                        })}
                    />

                    <div style={{ minWidth: '80px', textAlign: 'right' }}>{pag.total.toLocaleString()} rows</div>
                </div>
            </div>
            <div style={{ flex: 1, minHeight: 0, overflow: 'hidden', display: 'flex', flexDirection: 'column' }}>
                <div style={{ flex: 1, minHeight: 0, overflow: 'hidden' }}>
                    <DataGrid
                        key={activeTab.id}
                        data={
                            // Use result data if available, otherwise construct from schema for empty tables
                            results[activeTab.id]?.data ||
                            (tableSchemas[activeTab.title]?.length > 0
                                ? { columns: tableSchemas[activeTab.title].map((c) => c.name), rows: [] }
                                : null)
                        }
                        loading={results[activeTab.id]?.loading || false}
                        error={results[activeTab.id]?.error || null}
                        selectedIndices={selectedIndices}
                        onSelectionChange={setSelectedIndices}
                        onSort={onSort}
                        pendingChanges={pendingChanges[activeTab.id]}
                        highlightRowIndex={highlightRowIndex}
                        onCellEdit={onCellEdit}
                        primaryKeys={
                            new Set(
                                tableSchemas[activeTab.title]?.filter((c) => c.is_primary_key).map((c) => c.name) || []
                            )
                        }
                        foreignKeys={
                            new Set(
                                tableSchemas[activeTab.title]?.filter((c) => c.foreign_key).map((c) => c.name) || []
                            )
                        }
                        onDeleteRow={onRowDelete}
                        onRecoverRow={onRecoverRow}
                    />
                </div>
            </div>

            {/* Filter Panel */}
            <FilterModal
                isOpen={showFilterModal}
                onClose={() => setShowFilterModal(false)}
                columns={columns}
                filters={filters}
                onApply={onFiltersChange}
                dbType={dbType}
                anchorRef={filterButtonRef}
            />
        </>
    );
};
