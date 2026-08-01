import React, { useState, useEffect, useCallback, useRef } from 'react';
import { createPortal } from 'react-dom';
import { invoke } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { listen } from '@tauri-apps/api/event';
import { Connection, Credential, DbType, SshKey } from '../../types';
import styles from '../../styles/Welcome.module.css';
import connectionStyles from '../../styles/ConnectionWindow.module.css';
import { RiArrowDownSLine, RiCheckLine, RiFolderOpenLine } from 'react-icons/ri';
import { CiFloppyDisk } from 'react-icons/ci';
import { IoFlaskOutline } from 'react-icons/io5';
import { openErrorWindow, openVaultWindow } from '../../utils/windowManager';
import { DiMysql } from 'react-icons/di';
import { BiLogoPostgresql } from 'react-icons/bi';
import { SiSqlite } from 'react-icons/si';
import mainLayoutStyles from '../../styles/MainLayout.module.css';

type ConnectionSelectOption = {
    value: string;
    label: string;
};

const ConnectionSelect = ({
    value,
    options,
    onChange,
    ariaLabel,
    compact = false,
}: {
    value: string;
    options: ConnectionSelectOption[];
    onChange: (value: string) => void;
    ariaLabel: string;
    compact?: boolean;
}) => {
    const [isOpen, setIsOpen] = useState(false);
    const [activeIndex, setActiveIndex] = useState(0);
    const [menuPosition, setMenuPosition] = useState({
        left: 0,
        top: 0,
        width: 0,
        maxHeight: 240,
        openAbove: false,
    });
    const rootRef = useRef<HTMLDivElement>(null);
    const triggerRef = useRef<HTMLButtonElement>(null);
    const menuRef = useRef<HTMLDivElement>(null);
    const selectedIndex = Math.max(
        0,
        options.findIndex((option) => option.value === value),
    );
    const selectedOption = options[selectedIndex] ?? options[0];

    const openMenu = () => {
        const trigger = triggerRef.current;
        if (!trigger) return;

        const rect = trigger.getBoundingClientRect();
        const spaceBelow = window.innerHeight - rect.bottom - 8;
        const spaceAbove = rect.top - 8;
        const openAbove = spaceBelow < 180 && spaceAbove > spaceBelow;
        setMenuPosition({
            left: rect.left,
            top: openAbove ? rect.top - 4 : rect.bottom + 4,
            width: rect.width,
            maxHeight: Math.max(
                96,
                Math.min(240, openAbove ? spaceAbove - 4 : spaceBelow - 4),
            ),
            openAbove,
        });
        setActiveIndex(selectedIndex);
        setIsOpen(true);
    };

    const chooseOption = (option: ConnectionSelectOption) => {
        onChange(option.value);
        setIsOpen(false);
        requestAnimationFrame(() => triggerRef.current?.focus());
    };

    useEffect(() => {
        if (!isOpen) return;

        const handleOutsideClick = (event: MouseEvent) => {
            const target = event.target as Node;
            if (
                !rootRef.current?.contains(target) &&
                !menuRef.current?.contains(target)
            ) {
                setIsOpen(false);
            }
        };
        const closeOnLayoutChange = () => setIsOpen(false);
        document.addEventListener('mousedown', handleOutsideClick);
        window.addEventListener('resize', closeOnLayoutChange);
        window.addEventListener('scroll', closeOnLayoutChange, true);

        return () => {
            document.removeEventListener('mousedown', handleOutsideClick);
            window.removeEventListener('resize', closeOnLayoutChange);
            window.removeEventListener('scroll', closeOnLayoutChange, true);
        };
    }, [isOpen]);

    const handleKeyDown = (event: React.KeyboardEvent<HTMLButtonElement>) => {
        if (event.key === 'Escape') {
            setIsOpen(false);
            return;
        }
        if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
            event.preventDefault();
            if (!isOpen) {
                openMenu();
                return;
            }
            const direction = event.key === 'ArrowDown' ? 1 : -1;
            setActiveIndex((current) =>
                (current + direction + options.length) % options.length,
            );
            return;
        }
        if (event.key === 'Home' && isOpen) {
            event.preventDefault();
            setActiveIndex(0);
            return;
        }
        if (event.key === 'End' && isOpen) {
            event.preventDefault();
            setActiveIndex(options.length - 1);
            return;
        }
        if (event.key === 'Enter' || event.key === ' ') {
            event.preventDefault();
            if (isOpen) chooseOption(options[activeIndex]);
            else openMenu();
        }
    };

    return (
        <div ref={rootRef} className={connectionStyles.selectRoot}>
            <button
                ref={triggerRef}
                type="button"
                className={`${connectionStyles.selectTrigger} ${compact ? connectionStyles.selectTriggerCompact : ''}`}
                aria-label={ariaLabel}
                aria-haspopup="listbox"
                aria-expanded={isOpen}
                onClick={() => isOpen ? setIsOpen(false) : openMenu()}
                onKeyDown={handleKeyDown}
            >
                <span className={connectionStyles.selectValue}>
                    {selectedOption?.label}
                </span>
                <RiArrowDownSLine
                    size={18}
                    className={`${connectionStyles.selectChevron} ${isOpen ? connectionStyles.selectChevronOpen : ''}`}
                />
            </button>
            {isOpen && createPortal(
                <div
                    ref={menuRef}
                    className={connectionStyles.selectMenu}
                    role="listbox"
                    aria-label={ariaLabel}
                    style={{
                        left: menuPosition.left,
                        width: menuPosition.width,
                        maxHeight: menuPosition.maxHeight,
                        ...(menuPosition.openAbove
                            ? { bottom: window.innerHeight - menuPosition.top }
                            : { top: menuPosition.top }),
                    }}
                >
                    {options.map((option, index) => {
                        const selected = option.value === value;
                        return (
                            <button
                                key={option.value}
                                type="button"
                                role="option"
                                aria-selected={selected}
                                className={`${connectionStyles.selectOption} ${index === activeIndex ? connectionStyles.selectOptionActive : ''} ${selected ? connectionStyles.selectOptionSelected : ''}`}
                                onMouseEnter={() => setActiveIndex(index)}
                                onClick={() => chooseOption(option)}
                            >
                                <span className={connectionStyles.selectOptionLabel}>
                                    {option.label}
                                </span>
                                {selected && (
                                    <RiCheckLine
                                        size={16}
                                        className={connectionStyles.selectOptionCheck}
                                    />
                                )}
                            </button>
                        );
                    })}
                </div>,
                document.body,
            )}
        </div>
    );
};

const updatePortValue = (
    rawValue: string,
    setter: React.Dispatch<React.SetStateAction<number>>,
) => {
    if (!/^\d{0,5}$/.test(rawValue)) return;
    if (rawValue === '') {
        setter(0);
        return;
    }
    const nextValue = Number(rawValue);
    if (nextValue <= 65535) setter(nextValue);
};

const preventNonNumericPortKey = (event: React.KeyboardEvent<HTMLInputElement>) => {
    if (
        event.ctrlKey ||
        event.metaKey ||
        event.altKey ||
        event.key.length !== 1
    ) {
        return;
    }
    if (!/^\d$/.test(event.key)) event.preventDefault();
};

export const ConnectionWindow: React.FC = () => {
    // Parse connection ID from URL
    const params = new URLSearchParams(window.location.search);
    const connectionId = params.get('id');

    // State

    const [dbType, setDbType] = useState<DbType>('mysql');
    const [name, setName] = useState('');
    const [host, setHost] = useState('localhost');
    const [port, setPort] = useState(3306);
    const [databaseName, setDatabaseName] = useState('');
    const [credentialId, setCredentialId] = useState<string | undefined>();
    const [sslMode, setSslMode] = useState('');
    const [sshEnabled, setSshEnabled] = useState(false);
    const [sshHost, setSshHost] = useState('');
    const [sshPort, setSshPort] = useState(22);
    const [sshUsername, setSshUsername] = useState('');
    const [sshKeyId, setSshKeyId] = useState<string | undefined>();
    const [sshHostKeyPolicy, setSshHostKeyPolicy] = useState<'strict' | 'accept-new'>('strict');

    // Credential List
    const [credentials, setCredentials] = useState<Credential[]>([]);
    const [sshKeys, setSshKeys] = useState<SshKey[]>([]);

    // UI State
    const [isLoading, setIsLoading] = useState(false);
    const [isTesting, setIsTesting] = useState(false);
    const [testSuccess, setTestSuccess] = useState<boolean | null>(null);

    // Reset status on any change
    const resetStatus = () => {
        setTestSuccess(null);
    };

    // Update default port
    useEffect(() => {
        if (!connectionId) {
            const defaultPorts: Record<DbType, number> = {
                mysql: 3306,
                postgres: 5432,
                sqlite: 0
            };
            setPort(defaultPorts[dbType]);
        }
    }, [dbType, connectionId]);

    const fetchCredentials = useCallback(async () => {
        try {
            const creds = await invoke<Credential[]>('list_credentials');
            setCredentials(creds);
        } catch (e) {
            console.error(e);
        }
    }, []);

    const fetchSshKeys = useCallback(async () => {
        try {
            setSshKeys(await invoke<SshKey[]>('list_ssh_keys'));
        } catch (e) {
            console.error(e);
        }
    }, []);

    const refreshVaultItems = useCallback(async () => {
        await Promise.all([fetchCredentials(), fetchSshKeys()]);
    }, [fetchCredentials, fetchSshKeys]);

    // Initial data load.
    useEffect(() => {
        void refreshVaultItems();
        if (connectionId) {
            void loadConnection(parseInt(connectionId));
        }
    }, [connectionId, refreshVaultItems]);

    // Refresh immediately after the vault changes, and also when this window
    // regains focus in case the event occurred before its listener was ready.
    useEffect(() => {
        let disposed = false;
        let unlistenVaultChange: (() => void) | undefined;
        const refresh = () => {
            if (!disposed) void refreshVaultItems();
        };
        const unlistenPromise = listen('vault-changed', refresh);
        unlistenPromise.then((unlisten) => {
            if (disposed) unlisten();
            else unlistenVaultChange = unlisten;
        });

        const refreshWhenVisible = () => {
            if (document.visibilityState === 'visible') refresh();
        };
        window.addEventListener('focus', refresh);
        document.addEventListener('visibilitychange', refreshWhenVisible);

        return () => {
            disposed = true;
            unlistenVaultChange?.();
            window.removeEventListener('focus', refresh);
            document.removeEventListener('visibilitychange', refreshWhenVisible);
        };
    }, [refreshVaultItems]);

    const loadConnection = async (id: number) => {
        try {
            const conns = await invoke<Connection[]>('list_connections');
            const target = conns.find(c => c.id === id);
            if (target) {
                setDbType(target.db_type);
                setName(target.name);
                setHost(target.host);
                setPort(target.port);
                setDatabaseName(target.database_name || '');
                setCredentialId(target.credential_id);
                setSslMode(target.ssl_mode || '');
                setSshEnabled(Boolean(target.ssh_enabled));
                setSshHost(target.ssh_host || '');
                setSshPort(target.ssh_port || 22);
                setSshUsername(target.ssh_username || '');
                setSshKeyId(target.ssh_key_id);
                setSshHostKeyPolicy(target.ssh_host_key_policy || 'strict');
            }
        } catch (e) {
            console.error(e);
            openErrorWindow("Failed to load connection data", typeof e === 'string' ? e : 'An unknown error occurred.');
        }
    };

    const handleTestConnection = async () => {
        setIsTesting(true);
        setTestSuccess(null);

        try {
            await invoke('verify_connection_config', {
                dbType,
                host,
                port,
                databaseName: databaseName || null,
                credentialId: credentialId || null,
                sslMode: sslMode || null,
                sshEnabled,
                sshHost: sshEnabled ? sshHost : null,
                sshPort: sshEnabled ? sshPort : null,
                sshUsername: sshEnabled ? sshUsername : null,
                sshKeyId: sshEnabled ? sshKeyId || null : null,
                sshHostKeyPolicy: sshEnabled ? sshHostKeyPolicy : null,
            });
            setTestSuccess(true);
        } catch (e) {
            setTestSuccess(false);
            const msg = typeof e === 'string' ? e : 'Connection test failed';
            // Show inline error for small feedback, but also open window if critical

            // Open separate Error Window as requested
            openErrorWindow('Connection Failed', msg);
        } finally {
            setIsTesting(false);
        }
    };

    const handleSave = async () => {
        if (!name || !host || (sshEnabled && (!sshHost || !sshUsername || !sshKeyId))) {
            openErrorWindow(
                'Validation Error',
                sshEnabled
                    ? 'Name, database host, SSH host, SSH username, and a vaulted SSH key are required'
                    : 'Name and Host are required'
            );
            return;
        }

        setIsLoading(true);

        try {
            if (connectionId) {
                await invoke('update_connection', {
                    id: parseInt(connectionId),
                    name,
                    dbType,
                    host,
                    port,
                    databaseName: databaseName || null,
                    credentialId: credentialId || null,
                    sslMode: sslMode || null,
                    sshEnabled,
                    sshHost: sshEnabled ? sshHost : null,
                    sshPort: sshEnabled ? sshPort : null,
                    sshUsername: sshEnabled ? sshUsername : null,
                    sshKeyId: sshEnabled ? sshKeyId || null : null,
                    sshHostKeyPolicy: sshEnabled ? sshHostKeyPolicy : null,
                });
            } else {
                await invoke('save_connection', {
                    name,
                    dbType,
                    host,
                    port,
                    databaseName: databaseName || null,
                    credentialId: credentialId || null,
                    sslMode: sslMode || null,
                    sshEnabled,
                    sshHost: sshEnabled ? sshHost : null,
                    sshPort: sshEnabled ? sshPort : null,
                    sshUsername: sshEnabled ? sshUsername : null,
                    sshKeyId: sshEnabled ? sshKeyId || null : null,
                    sshHostKeyPolicy: sshEnabled ? sshHostKeyPolicy : null,
                });
            }
            // Close window on success
            const win = getCurrentWindow();
            await win.close();
        } catch (e) {
            const msg = typeof e === 'string' ? e : 'Failed to save connection';
            openErrorWindow('Save Failed', msg);
        } finally {
            setIsLoading(false);
        }
    };

    const handleCancel = async () => {
        const win = getCurrentWindow();
        await win.close();
    };

    const handleOpenVault = () => {
        void openVaultWindow();
    };

    return (
        <div style={{
            height: '100vh',
            background: 'var(--bg-primary)',
            color: 'var(--text-primary)',
            padding: '1.5rem',
            display: 'flex',
            flexDirection: 'column',
            fontFamily: 'Inter, system-ui, sans-serif'
        }}>
            <h2 className={styles.sectionTitle} style={{ marginBottom: '1.5rem' }}>
                {connectionId ? 'Edit Connection' : 'New Connection'}
            </h2>

            <div className={connectionStyles.formScroll}>
                {/* Database Type */}
                <div style={{ marginBottom: '1.5rem' }}>
                    <label style={{ fontSize: '0.85rem', color: 'var(--text-secondary)', marginBottom: '0.5rem', display: 'block' }}>
                        Database Type
                    </label>
                    <div style={{ display: 'flex', gap: '0.5rem' }}>
                        {(['mysql', 'postgres', 'sqlite'] as DbType[]).map(type => (
                            <button
                                key={type}
                                onClick={() => setDbType(type)}
                                style={{
                                    flex: 1,
                                    padding: '0.75rem',
                                    border: `2px solid ${dbType === type ? 'var(--accent-primary)' : 'var(--border-color)'}`,
                                    borderRadius: '8px',
                                    background: dbType === type ? 'var(--accent-primary)15' : 'var(--bg-tertiary)',
                                    cursor: 'pointer',
                                    display: 'flex',
                                    flexDirection: 'column',
                                    alignItems: 'center',
                                    gap: '0.5rem',
                                    color: 'var(--text-primary)',
                                    transition: 'all 0.15s ease'
                                }}
                            >
                                {type === 'mysql' && <DiMysql size={36} color="#00758F" />}
                                {type === 'postgres' && <BiLogoPostgresql size={36} color="#336791" />}
                                {type === 'sqlite' && <SiSqlite size={32} color="#003B57" />}
                                <span style={{ fontSize: '0.75rem', textTransform: 'capitalize' }}>
                                    {type === 'postgres' ? 'PostgreSQL' : type === 'mysql' ? 'MySQL' : 'SQLite'}
                                </span>
                            </button>
                        ))}
                    </div>
                </div>

                {/* Form Fields */}
                <div style={{ marginBottom: '1rem' }}>
                    <label style={{ fontSize: '0.85rem', color: 'var(--text-secondary)', marginBottom: '0.25rem', display: 'block' }}>
                        Connection Name
                    </label>
                    <input
                        type="text"
                        value={name}
                        onChange={e => { setName(e.target.value); resetStatus(); }}
                        placeholder="My Database"
                        style={{ width: '100%', padding: '0.75rem', border: '1px solid var(--border-color)', borderRadius: '6px', background: 'var(--bg-tertiary)', color: 'var(--text-primary)' }}
                    />
                </div>

                {dbType !== 'sqlite' ? (
                    <div style={{ display: 'flex', gap: '1rem', marginBottom: '1rem' }}>
                        <div style={{ flex: 2 }}>
                            <label style={{ fontSize: '0.85rem', color: 'var(--text-secondary)', marginBottom: '0.25rem', display: 'block' }}>Host</label>
                            <input
                                type="text"
                                value={host}
                                onChange={e => { setHost(e.target.value); resetStatus(); }}
                                placeholder="localhost"
                                style={{ width: '100%', padding: '0.75rem', border: '1px solid var(--border-color)', borderRadius: '6px', background: 'var(--bg-tertiary)', color: 'var(--text-primary)' }}
                            />
                        </div>
                        <div style={{ flex: 1 }}>
                            <label style={{ fontSize: '0.85rem', color: 'var(--text-secondary)', marginBottom: '0.25rem', display: 'block' }}>Port</label>
                            <input
                                type="text"
                                inputMode="numeric"
                                pattern="[0-9]*"
                                maxLength={5}
                                value={port || ''}
                                onKeyDown={preventNonNumericPortKey}
                                onChange={e => {
                                    updatePortValue(e.target.value, setPort);
                                    resetStatus();
                                }}
                                style={{ width: '100%', padding: '0.75rem', border: '1px solid var(--border-color)', borderRadius: '6px', background: 'var(--bg-tertiary)', color: 'var(--text-primary)' }}
                            />
                        </div>
                    </div>
                ) : (
                    <div style={{ marginBottom: '1rem' }}>
                        <label style={{ fontSize: '0.85rem', color: 'var(--text-secondary)', marginBottom: '0.25rem', display: 'block' }}>Database File Path</label>
                        <div style={{ display: 'flex', gap: '0.5rem' }}>
                            <input
                                type="text"
                                value={host}
                                onChange={e => { setHost(e.target.value); resetStatus(); }}
                                placeholder="/path/to/database.db"
                                style={{ flex: 1, padding: '0.75rem', border: '1px solid var(--border-color)', borderRadius: '6px', background: 'var(--bg-tertiary)', color: 'var(--text-primary)' }}
                            />
                            <button
                                className={mainLayoutStyles.browseBtn}
                                onClick={async () => {
                                    const { open } = await import('@tauri-apps/plugin-dialog');
                                    const selected = await open({
                                        multiple: false,
                                        filters: [{
                                            name: 'SQLite Database',
                                            extensions: ['db', 'sqlite', 'sqlite3']
                                        }]
                                    });
                                    if (selected) {
                                        setHost(selected as string);
                                        resetStatus();
                                    }
                                }}
                            >
                                <RiFolderOpenLine size={18} />
                                Browse
                            </button>
                        </div>
                    </div>
                )}

                {dbType !== 'sqlite' && (
                    <>
                        <div style={{ marginBottom: '1rem' }}>
                            <label style={{ fontSize: '0.85rem', color: 'var(--text-secondary)', marginBottom: '0.25rem', display: 'block' }}>
                                Database Name <span style={{ color: 'var(--text-tertiary)' }}>(optional)</span>
                            </label>
                            <input
                                type="text"
                                value={databaseName}
                                onChange={e => setDatabaseName(e.target.value)}
                                placeholder="mydb"
                                style={{ width: '100%', padding: '0.75rem', border: '1px solid var(--border-color)', borderRadius: '6px', background: 'var(--bg-tertiary)', color: 'var(--text-primary)' }}
                            />
                        </div>

                        <div style={{ marginBottom: '1.5rem' }}>
                            <div style={{ display: 'flex', justifyContent: 'space-between', marginBottom: '0.25rem' }}>
                                <label style={{ fontSize: '0.85rem', color: 'var(--text-secondary)' }}>Credentials</label>
                                <button
                                    onClick={handleOpenVault}
                                    style={{
                                        background: 'none',
                                        border: 'none',
                                        color: 'var(--accent-primary)',
                                        fontSize: '0.8rem',
                                        cursor: 'pointer',
                                        textDecoration: 'underline'
                                    }}
                                >
                                    Open Vault
                                </button>
                            </div>
                            <ConnectionSelect
                                value={credentialId || ''}
                                onChange={value => {
                                    setCredentialId(value || undefined);
                                    resetStatus();
                                }}
                                ariaLabel="Credentials"
                                options={[
                                    { value: '', label: 'No credentials' },
                                    ...credentials.map(credential => ({
                                        value: credential.id,
                                        label: `🔑 ${credential.name} (${credential.username})`,
                                    })),
                                ]}
                            />
                            <div style={{ marginTop: '0.5rem', fontSize: '0.8rem', color: 'var(--text-tertiary)' }}>
                                Manage your usernames and passwords securely in the Vault.
                            </div>
                        </div>

                        <div style={{
                            marginBottom: '1.5rem',
                            padding: '1rem',
                            border: `1px solid ${sshEnabled ? 'var(--accent-primary)' : 'var(--border-color)'}`,
                            borderRadius: 8,
                            background: 'var(--bg-secondary)'
                        }}>
                            <label style={{ display: 'flex', alignItems: 'center', gap: '0.6rem', cursor: 'pointer', fontWeight: 600 }}>
                                <input
                                    type="checkbox"
                                    checked={sshEnabled}
                                    onChange={e => { setSshEnabled(e.target.checked); resetStatus(); }}
                                />
                                Connect through an SSH tunnel
                            </label>

                            {sshEnabled && (
                                <div style={{ display: 'flex', flexDirection: 'column', gap: '0.8rem', marginTop: '1rem' }}>
                                    <div style={{ display: 'flex', gap: '0.75rem' }}>
                                        <div style={{ flex: 2 }}>
                                            <label style={{ display: 'block', fontSize: '0.78rem', marginBottom: 4 }}>SSH Server</label>
                                            <input value={sshHost} onChange={e => { setSshHost(e.target.value); resetStatus(); }} placeholder="bastion.example.com" style={{ width: '100%', padding: '0.65rem', border: '1px solid var(--border-color)', borderRadius: 6, background: 'var(--bg-tertiary)', color: 'var(--text-primary)' }} />
                                        </div>
                                        <div style={{ flex: 1 }}>
                                            <label style={{ display: 'block', fontSize: '0.78rem', marginBottom: 4 }}>SSH Port</label>
                                            <input
                                                type="text"
                                                inputMode="numeric"
                                                pattern="[0-9]*"
                                                maxLength={5}
                                                value={sshPort || ''}
                                                onKeyDown={preventNonNumericPortKey}
                                                onChange={e => {
                                                    updatePortValue(e.target.value, setSshPort);
                                                    resetStatus();
                                                }}
                                                style={{ width: '100%', padding: '0.65rem', border: '1px solid var(--border-color)', borderRadius: 6, background: 'var(--bg-tertiary)', color: 'var(--text-primary)' }}
                                            />
                                        </div>
                                    </div>
                                    <div>
                                        <label style={{ display: 'block', fontSize: '0.78rem', marginBottom: 4 }}>SSH Username</label>
                                        <input value={sshUsername} onChange={e => { setSshUsername(e.target.value); resetStatus(); }} placeholder="ubuntu" style={{ width: '100%', padding: '0.65rem', border: '1px solid var(--border-color)', borderRadius: 6, background: 'var(--bg-tertiary)', color: 'var(--text-primary)' }} />
                                    </div>
                                    <div>
                                        <div style={{ display: 'flex', justifyContent: 'space-between', marginBottom: 4 }}>
                                            <label style={{ fontSize: '0.78rem' }}>Private Key</label>
                                            <button onClick={handleOpenVault} style={{ border: 0, background: 'none', color: 'var(--accent-primary)', cursor: 'pointer' }}>Manage SSH keys</button>
                                        </div>
                                        <ConnectionSelect
                                            compact
                                            value={sshKeyId || ''}
                                            onChange={value => {
                                                setSshKeyId(value || undefined);
                                                resetStatus();
                                            }}
                                            ariaLabel="Private SSH key"
                                            options={[
                                                { value: '', label: 'Select a vaulted SSH key' },
                                                ...sshKeys.map(key => ({
                                                    value: key.id,
                                                    label: `🔐 ${key.name}`,
                                                })),
                                            ]}
                                        />
                                    </div>
                                    <div>
                                        <label style={{ display: 'block', fontSize: '0.78rem', marginBottom: 4 }}>Host-key verification</label>
                                        <ConnectionSelect
                                            compact
                                            value={sshHostKeyPolicy}
                                            onChange={value => {
                                                setSshHostKeyPolicy(value as 'strict' | 'accept-new');
                                                resetStatus();
                                            }}
                                            ariaLabel="Host-key verification"
                                            options={[
                                                {
                                                    value: 'strict',
                                                    label: 'Strict — host must already be trusted',
                                                },
                                                {
                                                    value: 'accept-new',
                                                    label: 'Trust on first use — reject changed keys',
                                                },
                                            ]}
                                        />
                                    </div>
                                    <div style={{ fontSize: '0.76rem', color: 'var(--text-tertiary)', lineHeight: 1.4 }}>
                                        Database Host above is resolved from the SSH server. Private keys remain in the OS vault; host identities are checked through OpenSSH known_hosts.
                                    </div>
                                </div>
                            )}
                        </div>
                    </>
                )}
            </div>

            {/* Error & Test Status */}
            {/* Error & Test Status (Error is now handled by popup, but we keep error state for button logic if needed) */}
            {/* Inline messages removed as per request */}

            {/* Footer Actions */}
            <div style={{ display: 'flex', gap: '1rem', paddingTop: '1rem', borderTop: '1px solid var(--border-color)' }}>
                <button
                    onClick={handleTestConnection}
                    disabled={isTesting}
                    style={{
                        flex: 1,
                        padding: '0.75rem',
                        border: testSuccess ? '1px solid #22c55e' : '1px solid var(--border-color)',
                        borderRadius: '6px',
                        background: testSuccess ? '#22c55e' : 'var(--bg-tertiary)',
                        color: testSuccess ? 'white' : 'var(--text-primary)',
                        cursor: isTesting ? 'wait' : 'pointer',
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'center',
                        gap: '0.5rem',
                        transition: 'all 0.2s'
                    }}
                >
                    {isTesting ? (
                        <>Testing...</>
                    ) : testSuccess ? (
                        <><RiCheckLine size={20} /> Connected</>
                    ) : (
                        <><IoFlaskOutline size={20} /> Test Connection</>
                    )}
                </button>
                <div style={{ flex: 0.5 }}></div>
                <button onClick={handleCancel} style={{ flex: 1, padding: '0.75rem', border: '1px solid var(--border-color)', borderRadius: '6px', background: 'transparent', color: 'var(--text-secondary)', cursor: 'pointer' }}>
                    Cancel
                </button>
                <button onClick={handleSave} disabled={isLoading} style={{ flex: 1, padding: '0.75rem', border: 'none', borderRadius: '6px', background: 'var(--accent-primary)', color: 'white', cursor: 'pointer', display: 'flex', alignItems: 'center', justifyContent: 'center', gap: '0.5rem' }}>
                    <CiFloppyDisk size={20} /> Save
                </button>
            </div>
        </div>
    );
};
