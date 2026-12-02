import React, { useEffect, useMemo, useState } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { getVersion } from '@tauri-apps/api/app';
import { open, save } from '@tauri-apps/plugin-dialog';
import { readTextFile, writeTextFile } from '@tauri-apps/plugin-fs';
import {
    RiAddLine,
    RiCloseLine,
    RiCodeSSlashLine,
    RiDeleteBin7Line,
    RiDownload2Line,
    RiEdit2Line,
    RiErrorWarningLine,
    RiMore2Fill,
    RiMoreFill,
    RiSearchLine,
    RiShieldKeyholeLine,
    RiTableLine,
    RiUpload2Line,
} from 'react-icons/ri';
import styles from '../styles/Welcome.module.css';
import { type Connection, type DbType } from '../types/index';
import { openConnectionWindow, openVaultWindow, openCredentialPromptWindow } from '../utils/windowManager';
import { checkForUpdates, type UpdateCheckResult } from '../utils/updateManager';
import { confirmWritableProduction } from '../utils/connectionSafety';
import { formatLastOpened, formatShortAgo, parseSqliteUtc } from '../utils/relativeTime';
import {
    forgetWorkspace,
    recallTabs,
    requestTabRestore,
    takeTabRestoreRequest,
    type RememberedTab,
} from '../utils/workspaceMemory';
import { getEngineDefinition } from '../features/connections/engineCapabilities';
import { confirmDialog } from './common/dialogService';
import * as api from '../api';
import { DatabaseIcon, FullscreenLoader, MenuButton, Spinner } from './common';

/** Engines shown on the first-run card. */
const SUPPORTED_ENGINES: DbType[] = ['postgres', 'mysql', 'sqlite', 'mssql', 'oracle'];

/** An engine logo on a light tile, so every brand colour stays readable on dark themes. */
const LogoTile = ({ dbType, size = 'large' }: { dbType: DbType; size?: 'large' | 'small' }) => (
    <span className={size === 'large' ? styles.logoTile : styles.logoTileSmall}>
        <DatabaseIcon dbType={dbType} size={size === 'large' ? 34 : 18} />
    </span>
);

const UPDATE_LABELS: Record<UpdateCheckResult['status'], string> = {
    available: 'Update available',
    skipped: 'Update available',
    'up-to-date': 'Up to date',
    error: 'Couldn’t check for updates',
};

/** The DB+ mark: a database cylinder with a plus, on the accent colour. */
const BrandMark = () => (
    <svg className={styles.brandMark} viewBox="0 0 48 48" aria-hidden="true">
        <rect width="48" height="48" rx="12" fill="var(--accent-primary)" />
        <g fill="none" stroke="#fff" strokeWidth="3" strokeLinecap="round">
            <ellipse cx="21" cy="15" rx="9" ry="3.6" />
            <path d="M12 15v17c0 2 4 3.6 9 3.6M30 15v7" />
            <path d="M12 23.5c0 2 4 3.6 9 3.6" />
            <path d="M35 28v10M30 33h10" />
        </g>
    </svg>
);

const formatEndpoint = (conn: Connection): string => {
    if (conn.db_type === 'sqlite') {
        const parts = conn.host.split(/[\\/]/);
        return parts[parts.length - 1] || conn.host;
    }
    return `${conn.host}:${conn.port}${conn.database_name ? `/${conn.database_name}` : ''}`;
};

interface RankedConnection {
    connection: Connection;
    openedAt: Date | null;
}

interface WelcomeScreenProps {
    onConnect: (connection: Connection) => void;
}

export const WelcomeScreen: React.FC<WelcomeScreenProps> = ({ onConnect }) => {
    const [connections, setConnections] = useState<Connection[]>([]);
    const [isConnecting, setIsConnecting] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [profileNotice, setProfileNotice] = useState<string | null>(null);
    const [checkingUpdate, setCheckingUpdate] = useState(false);
    const [updateStatus, setUpdateStatus] = useState<UpdateCheckResult['status'] | null>(null);
    const [appVersion, setAppVersion] = useState('');
    const [filter, setFilter] = useState('');

    useEffect(() => {
        void getVersion()
            .then(setAppVersion)
            .catch(() => setAppVersion(''));
    }, []);

    const fetchConnections = async () => {
        try {
            setConnections(await api.listConnections());
        } catch (e) {
            console.error(e);
        }
    };

    // Refresh when the window regains focus (e.g. after adding or editing a connection).
    useEffect(() => {
        void fetchConnections();
        void getCurrentWindow().center();
        const unlisten = getCurrentWindow().onFocusChanged(({ payload: focused }) => {
            if (focused) void fetchConnections();
        });
        return () => {
            void unlisten.then((f) => f());
        };
    }, []);

    // Most recently opened first; never-opened connections follow alphabetically.
    const ranked = useMemo<RankedConnection[]>(
        () =>
            connections
                .map((connection) => ({ connection, openedAt: parseSqliteUtc(connection.last_opened_at) }))
                .sort(
                    (a, b) =>
                        (b.openedAt?.getTime() ?? 0) - (a.openedAt?.getTime() ?? 0) ||
                        a.connection.name.localeCompare(b.connection.name)
                ),
        [connections]
    );

    const hero = ranked[0]?.openedAt ? ranked[0] : null;
    // `hero` is a new object whenever the list refreshes (window focus), so this re-reads the tabs a
    // workspace may have changed in the meantime.
    const rememberedTabs = useMemo<RememberedTab[]>(() => (hero ? recallTabs(hero.connection.id) : []), [hero]);

    const hasOtherConnections = ranked.length > (hero ? 1 : 0);
    const others = useMemo(() => {
        const rest = hero ? ranked.slice(1) : ranked;
        const query = filter.trim().toLowerCase();
        if (!query) return rest;
        return rest.filter(({ connection }) =>
            [connection.name, connection.host, connection.database_name ?? '', connection.db_type].some((field) =>
                field.toLowerCase().includes(query)
            )
        );
    }, [ranked, hero, filter]);

    const handleEdit = (conn: Connection) => {
        void openConnectionWindow(conn.id);
    };

    const handleDelete = async (conn: Connection) => {
        const confirmed = await confirmDialog({
            title: 'Delete connection?',
            message: `“${conn.name}” will be removed from DB+. Its vault credentials, SSH keys, and TLS profiles are kept.`,
            confirmLabel: 'Delete',
            danger: true,
        });
        if (!confirmed) return;
        try {
            await api.deleteConnection(conn.id);
            forgetWorkspace(conn.id);
            await fetchConnections();
        } catch (cause) {
            setError(typeof cause === 'string' ? cause : 'The connection could not be deleted.');
        }
    };

    const openNewConnection = () => {
        void openConnectionWindow();
    };

    const handleExportProfiles = async () => {
        setError(null);
        setProfileNotice(null);
        try {
            const path = await save({
                defaultPath: 'dbplus-connection-profiles.json',
                filters: [{ name: 'DB+ connection profiles', extensions: ['json'] }],
            });
            if (!path) return;
            const content = await api.exportConnectionProfiles();
            await writeTextFile(path, content);
            setProfileNotice(
                `Exported ${connections.length} sanitized connection profile(s). No secrets or vault IDs were included.`
            );
        } catch (cause) {
            setError(typeof cause === 'string' ? cause : 'Connection profile export failed.');
        }
    };

    const handleImportProfiles = async () => {
        setError(null);
        setProfileNotice(null);
        try {
            const path = await open({
                multiple: false,
                directory: false,
                filters: [{ name: 'DB+ connection profiles', extensions: ['json'] }],
            });
            if (!path || Array.isArray(path)) return;
            const content = await readTextFile(path);
            const relinkVaultItems = await confirmDialog({
                title: 'Re-link vault items?',
                message:
                    'Link imported profiles to local credentials, SSH keys, and TLS profiles whose display names match exactly. No secret material is imported.',
                confirmLabel: 'Re-link matches',
                cancelLabel: 'Import without linking',
            });
            const result = await api.importConnectionProfiles(content, relinkVaultItems);
            await fetchConnections();
            setProfileNotice(
                `Imported ${result.imported} profile(s). ${result.needs_secret_relink} profile(s) still need a local credential, TLS profile, or SSH key link.`
            );
        } catch (cause) {
            setError(typeof cause === 'string' ? cause : 'Connection profile import failed.');
        }
    };

    const handleConnect = async (conn: Connection) => {
        setError(null);

        if (!(await confirmWritableProduction(conn))) {
            takeTabRestoreRequest(conn.id);
            setError('Production connection cancelled. The connection name must match exactly.');
            return;
        }

        // A credential is required but missing (except for SQLite): ask for it first.
        if (conn.db_type !== 'sqlite' && !conn.credential_id) {
            void openCredentialPromptWindow(conn.id, conn.name);
            return;
        }

        setIsConnecting(true);
        try {
            await api.verifyConnectionById(conn.id);
            onConnect(conn);
        } catch (e) {
            takeTabRestoreRequest(conn.id);
            console.error('Failed to connect:', e);
            setError(typeof e === 'string' ? e : `Failed to connect: ${JSON.stringify(e)}`);
        } finally {
            setIsConnecting(false);
        }
    };

    /** Continue: reopen last time's tabs. */
    const handleContinue = (conn: Connection) => {
        if (rememberedTabs.length > 0) requestTabRestore(conn.id);
        void handleConnect(conn);
    };

    /** Open without restoring tabs (Start fresh, or any connection from the list). */
    const handleOpenFresh = (conn: Connection) => {
        takeTabRestoreRequest(conn.id);
        void handleConnect(conn);
    };

    // Enter continues when nothing else has focus.
    useEffect(() => {
        if (!hero || isConnecting) return;
        const onKeyDown = (event: KeyboardEvent) => {
            if (event.key !== 'Enter' || event.repeat || event.defaultPrevented) return;
            if (event.target instanceof HTMLElement && event.target !== document.body) return;
            event.preventDefault();
            handleContinue(hero.connection);
        };
        window.addEventListener('keydown', onKeyDown);
        return () => window.removeEventListener('keydown', onKeyDown);
    });

    const checkUpdates = async () => {
        setCheckingUpdate(true);
        const result = await checkForUpdates({ manual: true });
        setUpdateStatus(result.status);
        setCheckingUpdate(false);
    };

    const connectionMenu = (conn: Connection, buttonClassName: string) => (
        <MenuButton
            label={<RiMore2Fill size={17} />}
            ariaLabel={`More actions for ${conn.name}`}
            hideChevron
            align="right"
            buttonClassName={buttonClassName}
            items={[
                { label: 'Edit connection', icon: <RiEdit2Line size={14} />, onSelect: () => handleEdit(conn) },
                {
                    label: 'Delete',
                    icon: <RiDeleteBin7Line size={14} />,
                    danger: true,
                    onSelect: () => void handleDelete(conn),
                },
            ]}
        />
    );

    const renderHero = ({ connection, openedAt }: RankedConnection) => {
        const engine = getEngineDefinition(connection.db_type);
        const production = connection.environment === 'production';
        const tabCount = rememberedTabs.length;
        return (
            <>
                <p className={styles.caption}>{openedAt ? formatLastOpened(openedAt) : ''}</p>
                <section
                    className={styles.hero}
                    data-production={production || undefined}
                    aria-label={`Continue with ${connection.name}`}
                >
                    <span className={styles.watermark} aria-hidden="true">
                        <DatabaseIcon dbType={connection.db_type} size={240} color="currentColor" />
                    </span>
                    <div className={styles.heroHead}>
                        <LogoTile dbType={connection.db_type} />
                        <div className={styles.heroText}>
                            {production && (
                                <span className={styles.productionLabel}>
                                    <span className={styles.productionDot} aria-hidden="true" />
                                    Production{connection.read_only ? ' · read-only' : ''}
                                </span>
                            )}
                            <h1 className={styles.heroName}>{connection.name}</h1>
                            <p className={styles.heroMeta}>
                                {engine.label} · <span className={styles.mono}>{formatEndpoint(connection)}</span>
                            </p>
                        </div>
                    </div>

                    {tabCount > 0 && (
                        <div className={styles.tabs}>
                            <span className={styles.tabsLabel}>
                                You left {tabCount} {tabCount === 1 ? 'tab' : 'tabs'} open
                            </span>
                            <ul className={styles.tabList}>
                                {rememberedTabs.map((tab) => (
                                    <li key={`${tab.kind}-${tab.savedQueryId ?? tab.title}`} className={styles.tabChip}>
                                        {tab.kind === 'table' ? (
                                            <RiTableLine size={13} aria-hidden="true" />
                                        ) : (
                                            <RiCodeSSlashLine size={13} aria-hidden="true" />
                                        )}
                                        {tab.title}
                                    </li>
                                ))}
                            </ul>
                        </div>
                    )}

                    <div className={styles.heroActions}>
                        <button
                            type="button"
                            className={styles.continueButton}
                            onClick={() => handleContinue(connection)}
                        >
                            Continue
                            <kbd className={styles.kbd}>↵ Enter</kbd>
                        </button>
                        {tabCount > 0 && (
                            <button
                                type="button"
                                className={styles.secondaryButton}
                                onClick={() => handleOpenFresh(connection)}
                            >
                                Start fresh
                            </button>
                        )}
                        <span className={styles.heroMenu}>{connectionMenu(connection, styles.iconButton)}</span>
                    </div>
                </section>
            </>
        );
    };

    return (
        <div className={styles.container}>
            <FullscreenLoader isVisible={isConnecting} message="Connecting to database..." />

            <header className={styles.header}>
                <BrandMark />
                <span className={styles.wordmark}>DB+</span>
                <button type="button" className={styles.newButton} onClick={openNewConnection}>
                    <RiAddLine size={16} aria-hidden="true" /> New
                </button>
                <MenuButton
                    label={<RiMoreFill size={18} />}
                    ariaLabel="More: import, export, vault"
                    hideChevron
                    align="right"
                    buttonClassName={styles.iconButton}
                    items={[
                        {
                            label: 'Import profiles',
                            icon: <RiUpload2Line size={14} />,
                            onSelect: () => void handleImportProfiles(),
                        },
                        {
                            label: 'Export profiles',
                            icon: <RiDownload2Line size={14} />,
                            disabled: connections.length === 0,
                            onSelect: () => void handleExportProfiles(),
                        },
                        {
                            label: 'Credential vault',
                            icon: <RiShieldKeyholeLine size={14} />,
                            onSelect: () => void openVaultWindow(),
                        },
                    ]}
                />
            </header>

            <main className={styles.main}>
                {error && (
                    <div className={styles.alert} role="alert">
                        <RiErrorWarningLine size={17} aria-hidden="true" />
                        <span>{error}</span>
                        <button type="button" onClick={() => setError(null)} aria-label="Dismiss error">
                            <RiCloseLine size={16} />
                        </button>
                    </div>
                )}
                {profileNotice && (
                    <div className={styles.notice} role="status">
                        <span>{profileNotice}</span>
                        <button type="button" onClick={() => setProfileNotice(null)} aria-label="Dismiss">
                            <RiCloseLine size={16} />
                        </button>
                    </div>
                )}

                {connections.length === 0 ? (
                    <>
                        <p className={styles.caption}>Nothing to continue yet</p>
                        <section className={styles.hero} aria-label="Add your first connection">
                            <span className={styles.watermark} aria-hidden="true">
                                DB+
                            </span>
                            <div className={styles.heroText}>
                                <h1 className={styles.heroName}>Add your first connection</h1>
                                <p className={styles.heroMeta}>Passwords stay in your system keychain, never in DB+.</p>
                            </div>
                            <div className={styles.engineStrip}>
                                <span className={styles.tabsLabel}>Works with</span>
                                <ul className={styles.engineList}>
                                    {SUPPORTED_ENGINES.map((dbType) => (
                                        <li key={dbType} className={styles.engineItem}>
                                            <LogoTile dbType={dbType} size="small" />
                                            {getEngineDefinition(dbType).shortLabel}
                                        </li>
                                    ))}
                                </ul>
                            </div>
                            <div className={styles.heroActions}>
                                <button type="button" className={styles.continueButton} onClick={openNewConnection}>
                                    <RiAddLine size={17} aria-hidden="true" /> New connection
                                </button>
                                <button
                                    type="button"
                                    className={styles.secondaryButton}
                                    onClick={() => void handleImportProfiles()}
                                >
                                    Import profiles
                                </button>
                            </div>
                        </section>
                    </>
                ) : (
                    <>
                        {hero && renderHero(hero)}

                        {hasOtherConnections && (
                            <>
                                <div className={styles.listHeader}>
                                    <h2 className={styles.listTitle}>{hero ? 'Other connections' : 'Connections'}</h2>
                                    <label className={styles.filter}>
                                        <RiSearchLine size={14} aria-hidden="true" />
                                        <input
                                            value={filter}
                                            onChange={(event) => setFilter(event.target.value)}
                                            placeholder="Filter"
                                            aria-label="Filter connections"
                                            spellCheck={false}
                                        />
                                    </label>
                                </div>

                                <ul className={styles.list}>
                                    {others.map(({ connection, openedAt }) => (
                                        <li key={connection.id} className={styles.row}>
                                            <button
                                                type="button"
                                                className={styles.rowButton}
                                                onClick={() => handleOpenFresh(connection)}
                                                aria-label={`Open ${connection.name}`}
                                            >
                                                <LogoTile dbType={connection.db_type} size="small" />
                                                <span className={styles.rowName}>{connection.name}</span>
                                                <span className={styles.rowHost}>{formatEndpoint(connection)}</span>
                                                {connection.environment === 'production' && (
                                                    <span className={styles.rowProduction}>production</span>
                                                )}
                                                <span className={styles.rowWhen}>
                                                    {openedAt ? formatShortAgo(openedAt) : ''}
                                                </span>
                                            </button>
                                            {connectionMenu(connection, styles.rowMenuButton)}
                                        </li>
                                    ))}
                                </ul>
                                {others.length === 0 && filter.trim() && (
                                    <p className={styles.noMatches}>No connection matches “{filter.trim()}”.</p>
                                )}
                            </>
                        )}
                    </>
                )}
            </main>

            <footer className={styles.footer}>
                <span>v{appVersion || '—'}</span>
                <span aria-hidden="true">·</span>
                {checkingUpdate ? (
                    <Spinner size={12} label="Checking for updates" />
                ) : (
                    <button
                        type="button"
                        className={
                            updateStatus === 'available'
                                ? `${styles.linkButton} ${styles.updateReady}`
                                : styles.linkButton
                        }
                        title={
                            updateStatus === 'error' ? 'GitHub could not be reached. Check your connection.' : undefined
                        }
                        onClick={() => void checkUpdates()}
                    >
                        {updateStatus ? UPDATE_LABELS[updateStatus] : 'Check for updates'}
                    </button>
                )}
            </footer>
        </div>
    );
};
