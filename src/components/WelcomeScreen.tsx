import React, { useEffect, useState } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import styles from '../styles/Welcome.module.css';
import { type Connection, type DbType } from '../types/index';
import { RiEdit2Line, RiDeleteBin7Line, RiAddLine, RiShieldKeyholeLine } from 'react-icons/ri';
import { openConnectionWindow, openVaultWindow, openCredentialPromptWindow } from '../utils/windowManager';
import { DiMysql } from 'react-icons/di';
import { BiLogoPostgresql } from 'react-icons/bi';
import { SiSqlite } from 'react-icons/si';
import { checkForUpdates } from '../utils/updateManager';
import { getVersion } from '@tauri-apps/api/app';
import { confirmWritableProduction } from '../utils/connectionSafety';
import * as api from '../api';
import { FullscreenLoader } from './common/FullscreenLoader';

const getDbIcon = (dbType: DbType) => {
    switch (dbType) {
        case 'mysql':
            return <DiMysql size={30} color="#00758F" />;
        case 'postgres':
            return <BiLogoPostgresql size={30} color="#336791" />;
        case 'sqlite':
            return <SiSqlite size={26} color="#003B57" />;
        default:
            return <DiMysql size={30} color="#00758F" />;
    }
};

const formatConnectionDisplay = (conn: Connection): string => {
    if (conn.db_type === 'sqlite') {
        const parts = conn.host.split('/');
        return parts[parts.length - 1] || conn.host;
    }
    let display = `${conn.host}:${conn.port}`;
    if (conn.database_name) {
        display += `/${conn.database_name}`;
    }
    return display;
};

interface WelcomeScreenProps {
    onConnect: (connection: Connection) => void;
}

export const WelcomeScreen: React.FC<WelcomeScreenProps> = ({ onConnect }) => {
    const [connections, setConnections] = useState<Connection[]>([]);
    const [isConnecting, setIsConnecting] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [checkingUpdate, setCheckingUpdate] = useState(false);
    const [updateAvailable, setUpdateAvailable] = useState(false);
    const [appVersion, setAppVersion] = useState('');

    useEffect(() => {
        void getVersion()
            .then(setAppVersion)
            .catch(() => setAppVersion(''));
    }, []);

    const fetchConnections = async () => {
        try {
            const conns = await api.listConnections();
            setConnections(conns);
        } catch (e) {
            console.error(e);
        }
    };

    // Auto-refresh when window gains focus (e.g. after adding connection)
    useEffect(() => {
        fetchConnections();
        getCurrentWindow().center();

        const unlisten = getCurrentWindow().onFocusChanged(({ payload: focused }) => {
            if (focused) fetchConnections();
        });

        return () => {
            unlisten.then((f) => f());
        };
    }, []);

    const handleEdit = (conn: Connection) => {
        openConnectionWindow(conn.id);
    };

    const handleDeleteClick = (e: React.MouseEvent, id: number) => {
        e.stopPropagation();
        setDeleteTargetId(id);
    };

    const [deleteTargetId, setDeleteTargetId] = useState<number | null>(null);

    const confirmDelete = async () => {
        if (deleteTargetId) {
            try {
                await api.deleteConnection(deleteTargetId);
                fetchConnections();
            } catch (err) {
                console.error(err);
            } finally {
                setDeleteTargetId(null);
            }
        }
    };

    const openNewConnection = () => {
        openConnectionWindow();
    };

    const handleConnect = async (conn: Connection) => {
        setError(null);

        if (!confirmWritableProduction(conn)) {
            setError('Production connection cancelled. The connection name must match exactly.');
            return;
        }

        // Check if credential is required but missing (except for SQLite)
        if (conn.db_type !== 'sqlite' && !conn.credential_id) {
            openCredentialPromptWindow(conn.id, conn.name);
            return;
        }

        setIsConnecting(true);
        try {
            // Check connection first
            await api.verifyConnectionById(conn.id);
            onConnect(conn);
        } catch (e) {
            console.error('Failed to connect:', e);
            setError(typeof e === 'string' ? e : `Failed to connect: ${JSON.stringify(e)}`);
        } finally {
            setIsConnecting(false);
        }
    };

    return (
        <div className={styles.container}>
            <FullscreenLoader isVisible={isConnecting} message="Connecting to database..." />

            {/* Left Panel - Branding */}
            <div className={styles.leftPanel}>
                <h1 className={styles.title}>DB+</h1>
                <p className={styles.subtitle}>Premium SQL Client</p>
                <div style={{ marginTop: '2rem', fontSize: '5rem', color: 'var(--accent-primary)' }}>❖</div>
            </div>

            {/* Right Panel - Connections */}
            <div className={styles.rightPanel}>
                <div className={styles.headerRow}>
                    <h2 className={styles.sectionTitle}>Recent Connections</h2>
                    <div style={{ display: 'flex', gap: '0.5rem' }}>
                        <button className={styles.newBtn} onClick={openNewConnection}>
                            <RiAddLine size={18} /> New Connection
                        </button>
                    </div>
                </div>

                {error && (
                    <div style={{ color: '#ef4444', marginBottom: '1rem', fontSize: '0.9rem' }}>Error: {error}</div>
                )}

                {/* Connections List */}
                <div className={styles.connectionList}>
                    {connections.map((conn) => (
                        <div key={conn.id} className={styles.connectionCard} onClick={() => handleConnect(conn)}>
                            <div className={styles.iconPlaceholder}>{getDbIcon(conn.db_type)}</div>
                            <div className={styles.cardDetails}>
                                <div
                                    className={styles.cardTitle}
                                    style={{ display: 'flex', alignItems: 'center', gap: 7 }}
                                >
                                    {conn.name}
                                    <span
                                        style={{
                                            padding: '2px 6px',
                                            borderRadius: 999,
                                            fontSize: 9,
                                            fontWeight: 800,
                                            letterSpacing: '.06em',
                                            textTransform: 'uppercase',
                                            background:
                                                conn.environment === 'production'
                                                    ? '#dc2626'
                                                    : conn.environment === 'staging'
                                                      ? '#d97706'
                                                      : '#475569',
                                            color: '#fff',
                                        }}
                                    >
                                        {conn.environment ?? 'development'}
                                    </span>
                                    {conn.read_only && (
                                        <span style={{ color: '#16a34a', fontSize: 10, fontWeight: 800 }}>
                                            READ ONLY
                                        </span>
                                    )}
                                </div>
                                <div className={styles.cardSubtitle}>{formatConnectionDisplay(conn)}</div>
                            </div>

                            <div className={styles.cardActions}>
                                <button
                                    className={styles.actionBtn}
                                    onClick={(e) => {
                                        e.stopPropagation();
                                        handleEdit(conn);
                                    }}
                                >
                                    <RiEdit2Line size={16} />
                                </button>
                                <button className={styles.actionBtn} onClick={(e) => handleDeleteClick(e, conn.id)}>
                                    <RiDeleteBin7Line size={16} />
                                </button>
                            </div>
                        </div>
                    ))}
                    {connections.length === 0 && (
                        <div style={{ color: 'var(--text-secondary)', textAlign: 'center', padding: '2rem' }}>
                            <div style={{ marginBottom: '1rem' }}>No recent connections.</div>
                            <button className={styles.newBtn} onClick={openNewConnection}>
                                Create First Connection
                            </button>
                        </div>
                    )}
                </div>

                {/* Footer */}
                <div className={styles.footer}>
                    <div className={styles.version}>
                        Version {appVersion || '—'}
                        {checkingUpdate && <div className={styles.updateSpinner} title="Checking for updates..."></div>}
                        {!checkingUpdate && (
                            <button
                                className={styles.updateBtn}
                                onClick={async () => {
                                    setCheckingUpdate(true);
                                    const update = await checkForUpdates();
                                    setUpdateAvailable(Boolean(update));
                                    setCheckingUpdate(false);
                                }}
                            >
                                {updateAvailable ? 'Update Available' : 'Check for Updates'}
                            </button>
                        )}
                    </div>
                    <div className={styles.footerRight}>
                        <div className={styles.testConnection} onClick={openVaultWindow}>
                            <RiShieldKeyholeLine size={16} /> Credential Vault
                        </div>
                    </div>
                </div>
            </div>

            {/* Delete Confirmation Modal - Kept minimal for safety */}
            {deleteTargetId && (
                <div className={styles.modalOverlay} onClick={() => setDeleteTargetId(null)}>
                    <div className={styles.modalContent} onClick={(e) => e.stopPropagation()}>
                        <h3 className={styles.sectionTitle} style={{ marginTop: 0 }}>
                            Delete?
                        </h3>
                        <p style={{ color: 'var(--text-secondary)' }}>Remove this connection?</p>
                        <div className={styles.modalActions}>
                            <button className={styles.cancelButton} onClick={() => setDeleteTargetId(null)}>
                                Cancel
                            </button>
                            <button className={styles.deleteButton} onClick={confirmDelete}>
                                Delete
                            </button>
                        </div>
                    </div>
                </div>
            )}
        </div>
    );
};
