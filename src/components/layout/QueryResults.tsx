import React, { useEffect, useState } from 'react';
import {
    RiArrowDownSLine,
    RiArrowUpSLine,
    RiCheckboxCircleLine,
    RiErrorWarningLine,
    RiFileCopyLine,
    RiDownloadLine,
    RiTableLine,
    RiTerminalBoxLine,
} from 'react-icons/ri';
import { DataGrid } from '../datagrid/DataGrid';
import { MenuButton } from '../common/MenuButton';
import { Spinner } from '../common/Spinner';
import { type QueryResult, type TabResult } from '../../types/index';
import styles from '../../styles/QueryResults.module.css';

interface QueryResultsProps {
    result?: TabResult;
    visible: boolean;
    height: number;
    isResizing: boolean;
    onToggle: () => void;
    onStartResize: (e: React.MouseEvent) => void;
    selectedIndices: Set<number>;
    setSelectedIndices: (action: Set<number> | ((prev: Set<number>) => Set<number>)) => void;
    onSort: (column: string) => void;
    onCopy: (format: 'CSV' | 'JSON', source?: QueryResult) => void;
    onExport: (format: 'CSV' | 'JSON', source?: QueryResult) => void;
}

type View = number | 'messages';

const plural = (n: number, word: string) => `${n.toLocaleString()} ${word}${n === 1 ? '' : 's'}`;

/** Results panel for query tabs: one tab per result set plus a Messages log, like an IDE output pane. */
export const QueryResults: React.FC<QueryResultsProps> = ({
    result,
    visible,
    height,
    isResizing,
    onToggle,
    onStartResize,
    selectedIndices,
    setSelectedIndices,
    onSort,
    onCopy,
    onExport,
}) => {
    const sets = result?.allData?.length ? result.allData : result?.data ? [result.data] : [];
    const [view, setView] = useState<View>(0);

    // Each new run shows its last result set, or the error.
    useEffect(() => {
        if (result?.loading) return;
        setView(result?.error ? 'messages' : Math.max(0, sets.length - 1));
        setSelectedIndices(new Set());
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [result?.loading, result?.error, result?.allData]);

    const current = typeof view === 'number' ? sets[view] : undefined;
    const hasRun = !!result && (sets.length > 0 || !!result.error || result.loading);

    const selectView = (next: View) => {
        setView(next);
        setSelectedIndices(new Set());
    };

    const resultMenu = (kind: 'copy' | 'export') => {
        const verb = kind === 'copy' ? 'Copy' : 'Export';
        const run = kind === 'copy' ? onCopy : onExport;
        return (
            <MenuButton
                label={
                    <>
                        {kind === 'copy' ? <RiFileCopyLine size={14} /> : <RiDownloadLine size={14} />}
                        {verb}
                        {selectedIndices.size > 0 && <span className={styles.count}>{selectedIndices.size}</span>}
                    </>
                }
                buttonClassName={styles.toolButton}
                align="right"
                disabled={!current || current.columns.length === 0}
                title={
                    selectedIndices.size > 0
                        ? `${verb} ${plural(selectedIndices.size, 'selected row')}`
                        : `${verb} all rows of this result`
                }
                items={(['CSV', 'JSON'] as const).map((format) => ({
                    label: `${verb} as ${format}`,
                    onSelect: () => current && run(format, current),
                }))}
            />
        );
    };

    return (
        <section
            className={styles.panel}
            style={{
                height: visible ? height : 34,
                minHeight: visible ? 120 : 34,
                transition: isResizing ? 'none' : undefined,
            }}
        >
            {visible && (
                <div
                    className={styles.resizeHandle}
                    onMouseDown={(e) => {
                        e.preventDefault();
                        onStartResize(e);
                    }}
                    aria-hidden="true"
                />
            )}

            <header className={styles.header} onDoubleClick={onToggle}>
                <div className={styles.tabs} role="tablist" aria-label="Query output">
                    {sets.length === 0 && !result?.error ? (
                        <span className={`${styles.tab} ${styles.tabActive}`}>
                            <RiTableLine size={14} />
                            Results
                        </span>
                    ) : (
                        sets.map((set, index) => (
                            <button
                                key={index}
                                type="button"
                                role="tab"
                                aria-selected={view === index}
                                className={view === index ? `${styles.tab} ${styles.tabActive}` : styles.tab}
                                onClick={() => selectView(index)}
                            >
                                <RiTableLine size={14} />
                                {sets.length > 1 ? `Result ${index + 1}` : 'Results'}
                                <span className={styles.count}>{set.rows.length.toLocaleString()}</span>
                            </button>
                        ))
                    )}
                    <button
                        type="button"
                        role="tab"
                        aria-selected={view === 'messages'}
                        className={view === 'messages' ? `${styles.tab} ${styles.tabActive}` : styles.tab}
                        onClick={() => selectView('messages')}
                    >
                        <RiTerminalBoxLine size={14} />
                        Messages
                        {result?.error && <span className={styles.errorDot} aria-label="has error" />}
                    </button>
                </div>

                <div className={styles.actions} onDoubleClick={(e) => e.stopPropagation()}>
                    {result?.loading ? (
                        <span className={styles.meta}>
                            <Spinner size={12} /> Running…
                        </span>
                    ) : (
                        hasRun && (
                            <span className={styles.meta}>
                                {current && plural(current.rows.length, 'row')}
                                {current && result?.durationMs !== undefined && ' · '}
                                {result?.durationMs !== undefined && `${result.durationMs.toLocaleString()} ms`}
                            </span>
                        )
                    )}
                    {visible && resultMenu('copy')}
                    {visible && resultMenu('export')}
                    <button
                        type="button"
                        className={styles.iconButton}
                        onClick={onToggle}
                        aria-label={visible ? 'Collapse results' : 'Expand results'}
                        title={visible ? 'Collapse results' : 'Expand results'}
                    >
                        {visible ? <RiArrowDownSLine size={16} /> : <RiArrowUpSLine size={16} />}
                    </button>
                </div>
            </header>

            {visible && (
                <div className={styles.body}>
                    {view === 'messages' ? (
                        <div className={styles.messages}>
                            {!hasRun && <p className={styles.muted}>No queries run yet.</p>}
                            {result?.loading && (
                                <p className={styles.message}>
                                    <Spinner size={13} /> Executing…
                                </p>
                            )}
                            {result?.error && (
                                <div className={`${styles.message} ${styles.messageError}`}>
                                    <RiErrorWarningLine size={16} />
                                    <pre>{result.error}</pre>
                                </div>
                            )}
                            {!result?.loading &&
                                !result?.error &&
                                sets.map((set, index) => (
                                    <p key={index} className={`${styles.message} ${styles.messageOk}`}>
                                        <RiCheckboxCircleLine size={16} />
                                        {sets.length > 1 ? `Statement ${index + 1}: ` : ''}
                                        {set.columns.length > 0
                                            ? `${plural(set.rows.length, 'row')} returned`
                                            : 'Completed successfully'}
                                    </p>
                                ))}
                            {!result?.loading && result?.durationMs !== undefined && (
                                <p className={styles.muted}>Finished in {result.durationMs.toLocaleString()} ms</p>
                            )}
                        </div>
                    ) : current ? (
                        current.columns.length > 0 ? (
                            <DataGrid
                                data={current}
                                loading={!!result?.loading}
                                error={null}
                                onSort={onSort}
                                selectedIndices={selectedIndices}
                                onSelectionChange={setSelectedIndices}
                            />
                        ) : (
                            <div className={styles.empty}>
                                <RiCheckboxCircleLine size={22} />
                                <p>Statement executed. It returned no rows.</p>
                            </div>
                        )
                    ) : (
                        <div className={styles.empty}>
                            {result?.loading ? (
                                <Spinner size={22} label="Running query" />
                            ) : (
                                <>
                                    <RiTableLine size={22} />
                                    <p>Run a query to see its results here.</p>
                                    <p className={styles.muted}>
                                        <kbd>Ctrl</kbd> <kbd>Enter</kbd> runs the statement at the cursor
                                    </p>
                                </>
                            )}
                        </div>
                    )}
                </div>
            )}
        </section>
    );
};
