import React, { useState } from 'react';
import { RefreshIcon } from '../common/RefreshIcon';
import { useBusyAction } from '../../hooks/useBusyAction';
import { confirmDialog } from '../common/dialogService';
import {
    RiPulseLine,
    RiFileCopyLine,
    RiDownloadLine,
    RiArrowLeftSLine,
    RiArrowRightSLine,
    RiEyeOffLine,
    RiEyeLine,
    RiDeleteBinLine,
} from 'react-icons/ri';
import styles from '../../styles/MainLayout.module.css';
import { MenuButton } from '../common/MenuButton';
import { DataGrid } from '../datagrid/DataGrid';
import { type Tab, type SystemLog, type PaginationState } from '../../types/index';

interface LogTabViewProps {
    activeTab: Tab;
    logs: SystemLog[];
    paginationMap: Record<string, PaginationState>;
    setPaginationMap: React.Dispatch<React.SetStateAction<Record<string, PaginationState>>>;
    onCopy: (format: 'CSV' | 'JSON') => void;
    onExport: (format: 'CSV' | 'JSON') => void;
    onRefresh?: () => void | Promise<void>;
    onClear: () => Promise<void>;
}

export const LogTabView: React.FC<LogTabViewProps> = ({
    activeTab,
    logs,
    paginationMap,
    setPaginationMap,
    onCopy,
    onExport,
    onRefresh,
    onClear,
}) => {
    const refresh = useBusyAction(() => onRefresh?.());
    const [hideSuccess, setHideSuccess] = useState(false);
    const [selectedIndices, setSelectedIndices] = useState<Set<number>>(new Set());

    // Filter logs based on hideSuccess toggle
    const filteredLogs = hideSuccess ? logs.filter((l) => l.status.toLowerCase() !== 'success') : logs;

    // The total always follows the filtered list (never mutate the stored pagination object).
    const stored = paginationMap[activeTab.id];
    const pag = { page: stored?.page ?? 1, pageSize: stored?.pageSize ?? 50, total: filteredLogs.length };

    const totalPages = Math.ceil(pag.total / pag.pageSize) || 1;

    const setPage = (p: number) => setPaginationMap((prev) => ({ ...prev, [activeTab.id]: { ...pag, page: p } }));
    const setSize = (s: number) =>
        setPaginationMap((prev) => ({ ...prev, [activeTab.id]: { ...pag, pageSize: s, page: 1 } }));

    const start = (pag.page - 1) * pag.pageSize;
    const end = start + pag.pageSize;
    const paginatedLogs = filteredLogs.slice(start, end);

    return (
        <>
            <div className={styles.tableToolbar}>
                <div style={{ fontWeight: 600, display: 'flex', alignItems: 'center', gap: '0.5rem' }}>
                    <RiPulseLine size={16} />
                    {onRefresh && (
                        <button
                            className={styles.iconBtn}
                            onClick={() => void refresh.run()}
                            title="Refresh logs"
                            aria-label="Refresh logs"
                            aria-busy={refresh.busy}
                        >
                            <RefreshIcon spinning={refresh.busy} />
                        </button>
                    )}
                </div>

                {/* Hide Success Toggle */}
                <button
                    className={styles.secondaryBtn}
                    onClick={() => setHideSuccess(!hideSuccess)}
                    style={{
                        marginLeft: '0.5rem',
                        backgroundColor: hideSuccess ? 'rgba(239, 68, 68, 0.1)' : 'transparent',
                        borderColor: hideSuccess ? '#ef4444' : undefined,
                    }}
                    title={hideSuccess ? 'Show all logs' : 'Hide success logs'}
                >
                    {hideSuccess ? (
                        <RiEyeLine size={14} style={{ marginRight: 4 }} />
                    ) : (
                        <RiEyeOffLine size={14} style={{ marginRight: 4 }} />
                    )}
                    {hideSuccess ? 'Show All' : 'Hide Success'}
                </button>

                <button
                    className={styles.secondaryBtn}
                    onClick={async () => {
                        if (
                            await confirmDialog({
                                title: 'Clear application logs?',
                                message:
                                    'All retained local application events will be deleted. This cannot be undone.',
                                confirmLabel: 'Clear logs',
                                danger: true,
                            })
                        ) {
                            void onClear();
                        }
                    }}
                    title="Delete retained local events"
                >
                    <RiDeleteBinLine size={14} style={{ marginRight: 4 }} /> Clear logs
                </button>

                <MenuButton
                    label={
                        <>
                            <RiFileCopyLine size={14} /> Copy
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
                            <RiDownloadLine size={14} /> Export
                        </>
                    }
                    buttonClassName={styles.secondaryBtn}
                    items={[
                        { label: 'As CSV', onSelect: () => onExport('CSV') },
                        { label: 'As JSON', onSelect: () => onExport('JSON') },
                    ]}
                />

                {/* Pagination Controls */}
                <div
                    style={{
                        marginLeft: 'auto',
                        display: 'flex',
                        alignItems: 'center',
                        gap: '0.5rem',
                        fontSize: '0.85rem',
                    }}
                >
                    <button className={styles.iconBtn} disabled={pag.page === 1} onClick={() => setPage(pag.page - 1)}>
                        <RiArrowLeftSLine size={16} />
                    </button>
                    <span>
                        Page {pag.page} of {totalPages}
                    </span>
                    <button
                        className={styles.iconBtn}
                        disabled={pag.page === totalPages}
                        onClick={() => setPage(pag.page + 1)}
                    >
                        <RiArrowRightSLine size={16} />
                    </button>

                    <MenuButton
                        label={`${pag.pageSize} / page`}
                        buttonClassName={styles.secondaryBtn}
                        align="right"
                        items={[10, 20, 50, 100, 500].map((size) => ({
                            label: size.toLocaleString(),
                            selected: pag.pageSize === size,
                            onSelect: () => setSize(size),
                        }))}
                    />
                    <div style={{ minWidth: '80px', textAlign: 'right' }}>{pag.total} entries</div>
                </div>
            </div>
            <div style={{ flex: 1, minHeight: 0, overflow: 'hidden', display: 'flex', flexDirection: 'column' }}>
                <div style={{ flex: 1, minHeight: 0, overflow: 'hidden' }}>
                    <DataGrid
                        data={{
                            columns: [
                                'Time',
                                'Level',
                                'Event',
                                'Component',
                                'Outcome',
                                'Error Code',
                                'Correlation ID',
                                'Rows',
                            ],
                            rows: paginatedLogs.map((l) => [
                                l.time,
                                l.level,
                                l.event,
                                l.component,
                                l.outcome,
                                l.errorCode || 'none',
                                l.correlationId,
                                l.rows != null ? String(l.rows) : '-',
                            ]),
                        }}
                        loading={false}
                        error={null}
                        selectedIndices={selectedIndices}
                        onSelectionChange={setSelectedIndices}
                        onSort={() => {}}
                    />
                </div>
            </div>
        </>
    );
};
