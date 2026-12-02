import React, { useLayoutEffect, useRef, useState } from 'react';
import {
    RiAddLine,
    RiArrowDownSLine,
    RiArrowLeftSLine,
    RiArrowRightSLine,
    RiCloseLine,
    RiCodeSSlashLine,
    RiDatabase2Line,
    RiFilter3Line,
    RiRefreshLine,
    RiSearchLine,
    RiTableLine,
} from 'react-icons/ri';
import styles from '../../styles/AppPreview.module.css';

/** Logical size of the window being previewed, in CSS px at 100% scale. */
const WINDOW_WIDTH = 1280;
const WINDOW_HEIGHT = 760;

const TABLES = ['audit_log', 'categories', 'customers', 'invoices', 'order_items', 'orders', 'payments', 'products'];
const ACTIVE_TABLE = 'customers';
const COLUMNS = ['id', 'name', 'email', 'country', 'plan', 'created_at', 'status'];
const NAMES = ['Ada Lovelace', 'Alan Turing', 'Grace Hopper', 'Edsger Dijkstra', 'Barbara Liskov', 'Ken Thompson'];
const COUNTRIES = ['GB', 'US', 'NL', 'IN', 'DE', 'JP'];
const PLANS = ['free', 'pro', 'team'];

const ROWS = Array.from({ length: 40 }, (_, i) => {
    const name = NAMES[i % NAMES.length];
    return [
        String(1001 + i),
        name,
        `${name.split(' ')[0].toLowerCase()}${i}@example.com`,
        COUNTRIES[i % COUNTRIES.length],
        PLANS[(i * 7) % PLANS.length],
        `2026-0${(i % 9) + 1}-1${i % 10} 09:${String((i * 13) % 60).padStart(2, '0')}`,
        i % 5 === 3 ? 'inactive' : 'active',
    ];
});

interface AppPreviewProps {
    zoom: number;
}

/**
 * A static miniature of the workspace that applies `zoom` the same way MainLayout does
 * (lay out at 1/zoom of the window, then scale up), so it shows how much actually fits.
 */
export const AppPreview: React.FC<AppPreviewProps> = ({ zoom }) => {
    const viewportRef = useRef<HTMLDivElement>(null);
    const [fit, setFit] = useState(0.5);

    useLayoutEffect(() => {
        const viewport = viewportRef.current;
        if (!viewport) return;
        const update = () => setFit(viewport.clientWidth / WINDOW_WIDTH || 0.5);
        update();
        if (typeof ResizeObserver === 'undefined') return;
        const observer = new ResizeObserver(update);
        observer.observe(viewport);
        return () => observer.disconnect();
    }, []);

    return (
        <div className={styles.window} aria-hidden="true">
            <div className={styles.titleBar}>
                <span className={styles.dots}>
                    <span />
                    <span />
                    <span />
                </span>
                <span className={styles.windowTitle}>DB+ SQL Manager</span>
                <span className={styles.scaleBadge}>{Math.round(zoom * 100)}%</span>
            </div>

            <div ref={viewportRef} className={styles.viewport} style={{ height: WINDOW_HEIGHT * fit }}>
                <div
                    className={styles.app}
                    style={{
                        width: WINDOW_WIDTH / zoom,
                        height: WINDOW_HEIGHT / zoom,
                        transform: `scale(${zoom * fit})`,
                    }}
                >
                    <aside className={styles.sidebar}>
                        <div className={styles.dbPicker}>
                            <RiDatabase2Line size={16} />
                            <span>app_production</span>
                            <RiArrowDownSLine size={16} className={styles.pushRight} />
                        </div>
                        <div className={styles.search}>
                            <RiSearchLine size={14} />
                            <span>Search tables...</span>
                        </div>
                        <div className={styles.sectionLabel}>Tables · {TABLES.length}</div>
                        {TABLES.map((table) => (
                            <div
                                key={table}
                                className={
                                    table === ACTIVE_TABLE
                                        ? `${styles.tableItem} ${styles.tableItemActive}`
                                        : styles.tableItem
                                }
                            >
                                <RiTableLine size={15} />
                                {table}
                            </div>
                        ))}
                    </aside>

                    <main className={styles.main}>
                        <div className={styles.tabBar}>
                            <div className={`${styles.tab} ${styles.tabActive}`}>
                                <RiTableLine size={14} />
                                customers
                                <RiCloseLine size={14} />
                            </div>
                            <div className={styles.tab}>
                                <RiTableLine size={14} />
                                orders
                            </div>
                            <div className={styles.tab}>
                                <RiCodeSSlashLine size={14} />
                                Query 1
                            </div>
                        </div>

                        <div className={styles.toolbar}>
                            <span className={styles.toolButton}>
                                <RiRefreshLine size={15} />
                                Refresh
                            </span>
                            <span className={styles.toolButton}>
                                <RiFilter3Line size={15} />
                                Filter
                            </span>
                            <span className={`${styles.toolButton} ${styles.toolPrimary}`}>
                                <RiAddLine size={15} />
                                Add row
                            </span>
                            <span className={`${styles.pager} ${styles.pushRight}`}>
                                <RiArrowLeftSLine size={16} />
                                1–100 of 2,481
                                <RiArrowRightSLine size={16} />
                            </span>
                        </div>

                        <div className={styles.grid}>
                            <table>
                                <thead>
                                    <tr>
                                        {COLUMNS.map((column) => (
                                            <th key={column}>{column}</th>
                                        ))}
                                    </tr>
                                </thead>
                                <tbody>
                                    {ROWS.map((row, rowIndex) => (
                                        <tr key={row[0]} className={rowIndex === 2 ? styles.selectedRow : undefined}>
                                            {row.map((value, i) => (
                                                <td
                                                    key={COLUMNS[i]}
                                                    className={value === 'inactive' ? styles.muted : undefined}
                                                >
                                                    {value}
                                                </td>
                                            ))}
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </div>
                    </main>
                </div>
            </div>
        </div>
    );
};
