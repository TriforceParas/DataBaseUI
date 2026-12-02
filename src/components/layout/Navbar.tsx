import React, { useState, useEffect, useRef } from 'react';
import { RefreshIcon } from '../common/RefreshIcon';
import { useBusyAction } from '../../hooks/useBusyAction';
import { MenuItem } from '../common/Menu';
import { handleMenuKeyNavigation } from '../common/menuKeyboard';
import menuStyles from '../../styles/Menu.module.css';
import styles from '../../styles/MainLayout.module.css';
import { Icons } from '../../assets/icons';
import { WindowControls } from './WindowControls';
import { Portal } from '../common/Portal';
import { type Connection, type SessionHealth } from '../../types';
import { DatabaseIcon } from '../common';

interface NavbarProps {
    sidebarOpen: boolean;
    setSidebarOpen: (v: boolean) => void;
    showDbMenu: boolean;
    setShowDbMenu: (v: boolean) => void;
    setShowPreferences: (v: boolean) => void;
    handleAddTableTab: () => void;
    fetchTables: () => void | Promise<void>;
    handleAddQuery: () => void;
    showChangelog: boolean;
    setShowChangelog: (v: boolean) => void;
    totalChanges: number;
    handleOpenLogs: () => void;
    handleOpenEditWindow: () => void;
    showEditWindow: boolean;
    handleOpenSchema: () => void;
    connection: Connection;
    savedConnections: Connection[];
    onSwitchConnection: (conn: Connection) => void;
    searchQuery: string;
    onSearchChange: (query: string) => void;
    enableChangeLog: boolean;
    connectionHealth: SessionHealth | null;
    isReconnecting: boolean;
}

export const Navbar: React.FC<NavbarProps> = ({
    sidebarOpen,
    setSidebarOpen,
    showDbMenu,
    setShowDbMenu,
    setShowPreferences,
    handleAddTableTab,
    fetchTables,
    handleAddQuery,
    showChangelog,
    setShowChangelog,
    totalChanges,
    handleOpenLogs,
    handleOpenEditWindow,
    showEditWindow,
    handleOpenSchema,
    connection,
    savedConnections,
    onSwitchConnection,
    searchQuery,
    onSearchChange,
    enableChangeLog,
    connectionHealth,
    isReconnecting,
}) => {
    const refreshTables = useBusyAction(fetchTables);
    const [showConnectionMenu, setShowConnectionMenu] = useState(false);
    const [isSearchActive, setIsSearchActive] = useState(false);

    // Close connection menu on outside click
    useEffect(() => {
        const handleClickOutside = (event: MouseEvent) => {
            const target = event.target as HTMLElement;
            if (
                showConnectionMenu &&
                !target.closest('[data-connection-dropdown]') &&
                !target.closest('[data-connection-trigger]')
            ) {
                setShowConnectionMenu(false);
            }
        };
        document.addEventListener('mousedown', handleClickOutside);
        return () => document.removeEventListener('mousedown', handleClickOutside);
    }, [showConnectionMenu]);

    const dbButtonRef = useRef<HTMLDivElement>(null);
    const [dbDropdownPos, setDbDropdownPos] = useState({ top: 0, left: 0 });

    const handleDbClick = (e: React.MouseEvent) => {
        e.stopPropagation();
        if (!showDbMenu && dbButtonRef.current) {
            const rect = dbButtonRef.current.getBoundingClientRect();
            setDbDropdownPos({
                top: rect.bottom + 5,
                left: rect.left,
            });
            setShowDbMenu(true);
        } else {
            setShowDbMenu(false);
        }
    };

    const handleSearchClick = () => {
        if (!isSearchActive) {
            setIsSearchActive(true);
            // Focus the input after render
            setTimeout(() => {
                const input = document.getElementById('navbar-search-input');
                input?.focus();
            }, 0);
        } else {
            setIsSearchActive(false);
            onSearchChange('');
        }
    };

    const environmentColor = {
        development: '#166534',
        test: '#6d28d9',
        staging: '#b45309',
        production: '#b91c1c',
    }[connection.environment];
    const healthLabel = isReconnecting
        ? 'Reconnecting…'
        : connectionHealth?.healthy === false
          ? 'Offline'
          : connectionHealth?.latency_ms != null
            ? `${connectionHealth.latency_ms} ms`
            : 'Connecting…';
    const healthColor =
        isReconnecting || connectionHealth == null ? '#f59e0b' : connectionHealth.healthy ? '#10b981' : '#ef4444';
    const healthTitle = connectionHealth?.healthy === false ? `Disconnected: ${connectionHealth.message}` : healthLabel;

    return (
        <div
            className={styles.navBar}
            data-tauri-drag-region
            style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '0.5rem' }}
        >
            {/* LEFT SECTION - DB+, Connection, Refresh, Search, Sidebar, Divider, SQL, + */}
            {/* LEFT SECTION - DB+, Connection, Refresh, Search, Sidebar, Divider, SQL, + */}
            <div
                style={{
                    display: 'flex',
                    alignItems: 'center',
                    gap: '0.5rem',
                    flexShrink: 1,
                    minWidth: 0,
                    overflow: 'hidden',
                }}
            >
                <div
                    className={styles.sidebarHeaderStub}
                    style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}
                >
                    {/* LEFT: DB+ Menu */}
                    <div style={{ display: 'flex', alignItems: 'center' }}>
                        {!isSearchActive && (
                            <div style={{ position: 'relative', flexShrink: 0 }}>
                                <div
                                    ref={dbButtonRef}
                                    onClick={handleDbClick}
                                    data-dropdown-trigger="true"
                                    style={{
                                        fontWeight: 900,
                                        fontSize: '1.2rem',
                                        color: 'var(--text-primary)',
                                        cursor: 'pointer',
                                        display: 'flex',
                                        alignItems: 'center',
                                        gap: '4px',
                                        userSelect: 'none',
                                    }}
                                >
                                    <div
                                        style={{
                                            background: 'var(--accent-primary)',
                                            color: '#fff',
                                            borderRadius: '4px',
                                            padding: '0 4px',
                                            pointerEvents: 'none',
                                        }}
                                    >
                                        DB
                                    </div>
                                    +
                                </div>
                                {showDbMenu && (
                                    <Portal>
                                        {/* Backdrop */}
                                        <div
                                            style={{
                                                position: 'fixed',
                                                top: 0,
                                                left: 0,
                                                right: 0,
                                                bottom: 0,
                                                zIndex: 9998,
                                            }}
                                            onClick={() => setShowDbMenu(false)}
                                            onContextMenu={(e) => {
                                                e.preventDefault();
                                                setShowDbMenu(false);
                                            }}
                                        />
                                        <div
                                            role="menu"
                                            className={menuStyles.panel}
                                            data-dropdown="true"
                                            style={{
                                                position: 'fixed',
                                                top: dbDropdownPos.top,
                                                left: dbDropdownPos.left,
                                                zIndex: 9999,
                                            }}
                                            onClick={(e) => e.stopPropagation()}
                                            onKeyDown={(e) => e.key === 'Escape' && setShowDbMenu(false)}
                                        >
                                            <MenuItem
                                                icon={<Icons.Settings size={14} />}
                                                onSelect={() => {
                                                    setShowPreferences(true);
                                                    setShowDbMenu(false);
                                                }}
                                            >
                                                Preferences
                                            </MenuItem>
                                        </div>
                                    </Portal>
                                )}
                            </div>
                        )}
                    </div>

                    {/* RIGHT: Connection, Refresh, Search, Sidebar Toggle, Divider */}
                    <div style={{ display: 'flex', alignItems: 'center', gap: '0.5rem' }}>
                        {/* Connection Switcher */}
                        {!isSearchActive && (
                            <div style={{ position: 'relative', flexShrink: 0 }}>
                                <button
                                    className={styles.iconBtn}
                                    onClick={(e) => {
                                        e.stopPropagation();
                                        setShowConnectionMenu(!showConnectionMenu);
                                    }}
                                    data-connection-trigger
                                    title="Switch Connection"
                                    id="connection-switcher-btn"
                                    style={{
                                        width: '58px',
                                        height: '32px',
                                        display: 'flex',
                                        alignItems: 'center',
                                        justifyContent: 'space-between',
                                        gap: '6px',
                                        padding: '4px 8px 4px 4px',
                                        borderRadius: '6px',
                                    }}
                                >
                                    <div
                                        style={{
                                            width: '24px',
                                            height: '24px',
                                            display: 'flex',
                                            alignItems: 'center',
                                            justifyContent: 'center',
                                            backgroundColor: 'var(--bg-tertiary)',
                                            borderRadius: '4px',
                                            flexShrink: 0,
                                        }}
                                    >
                                        <DatabaseIcon dbType={connection.db_type} size={18} />
                                    </div>
                                    <Icons.ChevronDown size={12} style={{ opacity: 0.7 }} />
                                </button>

                                {showConnectionMenu && (
                                    <div
                                        data-connection-dropdown
                                        role="menu"
                                        aria-label="Switch connection"
                                        className={menuStyles.panel}
                                        onClick={(e) => e.stopPropagation()}
                                        onKeyDown={(e) => {
                                            if (e.key === 'Escape') setShowConnectionMenu(false);
                                            else handleMenuKeyNavigation(e);
                                        }}
                                        style={{
                                            position: 'fixed',
                                            top: 48,
                                            zIndex: 99999,
                                            minWidth: 240,
                                            maxHeight: 320,
                                            overflowY: 'auto',
                                        }}
                                    >
                                        <div className={styles.menuSectionLabel}>Connections</div>
                                        {savedConnections.length === 0 ? (
                                            <div className={styles.menuEmpty}>No saved connections</div>
                                        ) : (
                                            savedConnections.map((conn) => (
                                                <MenuItem
                                                    key={conn.id}
                                                    icon={<DatabaseIcon dbType={conn.db_type} size={16} />}
                                                    selected={conn.id === connection.id}
                                                    hint={conn.environment === 'production' ? 'PROD' : undefined}
                                                    onSelect={() => {
                                                        onSwitchConnection(conn);
                                                        setShowConnectionMenu(false);
                                                    }}
                                                >
                                                    {conn.name}
                                                </MenuItem>
                                            ))
                                        )}
                                    </div>
                                )}
                            </div>
                        )}

                        {/* Refresh Button */}
                        {!isSearchActive && (
                            <button
                                className={styles.iconBtn}
                                onClick={() => void refreshTables.run()}
                                title="Refresh tables"
                                aria-label="Refresh tables"
                                aria-busy={refreshTables.busy}
                                style={{ flexShrink: 0 }}
                            >
                                <RefreshIcon spinning={refreshTables.busy} size={16} />
                            </button>
                        )}

                        {/* Search */}
                        {isSearchActive ? (
                            <div style={{ display: 'flex', alignItems: 'center', gap: '2px', flexShrink: 0, flex: 1 }}>
                                <input
                                    id="navbar-search-input"
                                    type="text"
                                    value={searchQuery}
                                    onChange={(e) => onSearchChange(e.target.value)}
                                    placeholder="Search..."
                                    style={{
                                        width: '100%',
                                        padding: '0.25rem 0.5rem',
                                        fontSize: '0.85rem',
                                        border: '1px solid var(--border-color)',
                                        borderRadius: '4px',
                                        backgroundColor: 'var(--bg-tertiary)',
                                        color: 'var(--text-primary)',
                                        outline: 'none',
                                    }}
                                    onKeyDown={(e) => {
                                        if (e.key === 'Escape') {
                                            handleSearchClick();
                                        }
                                    }}
                                />
                                <button className={styles.iconBtn} onClick={handleSearchClick} title="Close Search">
                                    <Icons.X size={16} />
                                </button>
                            </div>
                        ) : (
                            <button
                                className={styles.iconBtn}
                                onClick={handleSearchClick}
                                title="Search"
                                style={{ flexShrink: 0 }}
                            >
                                <Icons.Search size={16} />
                            </button>
                        )}

                        {/* Sidebar Toggle */}
                        <button
                            className={styles.iconBtn}
                            onClick={() => setSidebarOpen(!sidebarOpen)}
                            title={sidebarOpen ? 'Hide Sidebar' : 'Show Sidebar'}
                            style={{ flexShrink: 0 }}
                        >
                            {sidebarOpen ? <Icons.SidebarClose size={16} /> : <Icons.SidebarOpen size={16} />}
                        </button>

                        {/* Divider */}
                        <div className={styles.verticalDivider} style={{ flexShrink: 0, margin: '0' }}></div>
                    </div>
                </div>

                {/* SQL and + buttons */}
                <button
                    className={styles.outlineBtn}
                    onClick={handleAddQuery}
                    title="New SQL Query"
                    style={{ flexShrink: 0, marginLeft: '0.5rem' }}
                >
                    SQL
                </button>
                <button
                    className={styles.outlineBtn}
                    onClick={handleAddTableTab}
                    title="New Table"
                    style={{
                        width: '26px',
                        height: '26px',
                        padding: 0,
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'center',
                        flexShrink: 0,
                    }}
                >
                    <Icons.Plus size={14} />
                </button>
            </div>

            {/* CENTER SECTION - Compact connection status (can shrink) */}
            <div
                style={{
                    flex: 1,
                    display: 'flex',
                    justifyContent: 'center',
                    alignItems: 'center',
                    minWidth: 0,
                    overflow: 'hidden',
                }}
                data-tauri-drag-region
            >
                <div
                    data-tauri-drag-region
                    style={{
                        display: 'flex',
                        alignItems: 'center',
                        gap: '7px',
                        minWidth: 0,
                        overflow: 'hidden',
                        whiteSpace: 'nowrap',
                    }}
                    title={`${connection.environment.toUpperCase()} • ${connection.name}${connection.read_only ? ' • READ ONLY' : ''} • ${healthTitle}`}
                >
                    <span
                        style={{
                            padding: '2px 6px',
                            borderRadius: '4px',
                            backgroundColor: environmentColor,
                            color: '#fff',
                            fontSize: '0.65rem',
                            fontWeight: 750,
                            letterSpacing: '.035em',
                            lineHeight: 1.35,
                            userSelect: 'none',
                            pointerEvents: 'none',
                            flexShrink: 0,
                        }}
                    >
                        {connection.environment.toUpperCase()}
                    </span>
                    <div style={{ pointerEvents: 'none', display: 'flex' }}>
                        <DatabaseIcon dbType={connection.db_type} size={16} />
                    </div>
                    <span
                        data-tauri-drag-region
                        style={{
                            fontSize: '0.9rem',
                            fontWeight: 400,
                            color: 'var(--text-secondary)',
                            opacity: 0.7,
                            userSelect: 'none',
                            pointerEvents: 'none',
                            whiteSpace: 'nowrap',
                            overflow: 'hidden',
                            textOverflow: 'ellipsis',
                        }}
                    >
                        {connection.name}
                    </span>
                    {connection.read_only && (
                        <span
                            style={{
                                color: '#b45309',
                                fontSize: '0.65rem',
                                fontWeight: 750,
                                letterSpacing: '.035em',
                                userSelect: 'none',
                                pointerEvents: 'none',
                                flexShrink: 0,
                            }}
                        >
                            READ ONLY
                        </span>
                    )}
                    <span
                        role="status"
                        aria-live="polite"
                        title={healthTitle}
                        style={{
                            display: 'flex',
                            alignItems: 'center',
                            gap: '4px',
                            color: 'var(--text-secondary)',
                            fontSize: '0.7rem',
                            opacity: 0.85,
                            userSelect: 'none',
                            pointerEvents: 'none',
                            flexShrink: 0,
                        }}
                    >
                        <span
                            aria-hidden="true"
                            style={{
                                width: 6,
                                height: 6,
                                borderRadius: '50%',
                                backgroundColor: healthColor,
                                flexShrink: 0,
                            }}
                        />
                        {healthLabel}
                    </span>
                </div>
            </div>

            {/* RIGHT SECTION - Changes, Logs, Schema, Edit, Window Controls */}
            <div style={{ display: 'flex', alignItems: 'center', height: '100%', flexShrink: 0 }}>
                {enableChangeLog && (
                    <button
                        className={`${styles.iconBtn} ${totalChanges > 0 ? styles.changesBtnPending : ''}`}
                        onClick={() => {
                            if (showChangelog) {
                                // Just close changelog
                                setShowChangelog(false);
                            } else {
                                // Close edit pane first, then open changelog
                                if (showEditWindow) {
                                    handleOpenEditWindow();
                                }
                                setShowChangelog(true);
                            }
                        }}
                        title="Pending Changes"
                        style={{
                            width: 'auto',
                            padding: '0.25rem 0.6rem',
                            gap: '0.5rem',
                            borderRadius: '6px',
                            backgroundColor: showChangelog ? 'var(--bg-tertiary)' : 'transparent',
                            border: '1px solid var(--border-color)',
                            flexShrink: 0,
                            marginRight: '0.5rem',
                            height: '28px',
                        }}
                    >
                        <span style={{ fontSize: '0.85rem', fontWeight: 500 }}>Changes</span>
                        {totalChanges > 0 && <span style={{ fontSize: '0.85rem', opacity: 0.8 }}>{totalChanges}</span>}
                        <div
                            style={{
                                width: 6,
                                height: 6,
                                borderRadius: '50%',
                                backgroundColor: totalChanges > 0 ? '#f59e0b' : '#10b981',
                                opacity: 1,
                            }}
                        />
                    </button>
                )}
                <div className={styles.verticalDivider} style={{ marginRight: 0 }}></div>
                <div
                    style={{
                        display: 'flex',
                        alignItems: 'center',
                        height: '100%',
                        flexShrink: 0,
                        gap: '0.5rem',
                        padding: '0 0.25rem',
                    }}
                >
                    <button className={styles.iconBtn} onClick={handleOpenLogs} title="Logs">
                        <Icons.Activity size={16} />
                    </button>
                    <button className={styles.iconBtn} onClick={handleOpenSchema} title="Schema">
                        <Icons.Schema size={16} />
                    </button>
                    <button
                        className={styles.iconBtn}
                        onClick={() => {
                            if (showEditWindow) {
                                // Just close the edit pane
                                handleOpenEditWindow();
                            } else {
                                // Close changelog first, then open edit pane
                                if (showChangelog) {
                                    setShowChangelog(false);
                                }
                                handleOpenEditWindow();
                            }
                        }}
                        title={showEditWindow ? 'Close Edit Pane' : 'Open Edit Pane'}
                        style={{
                            backgroundColor: showEditWindow ? 'var(--bg-tertiary)' : 'transparent',
                        }}
                    >
                        <Icons.ListPlus size={16} />
                    </button>
                </div>
                <div className={styles.verticalDivider} style={{ margin: 0 }}></div>
                <WindowControls />
            </div>
        </div>
    );
};
