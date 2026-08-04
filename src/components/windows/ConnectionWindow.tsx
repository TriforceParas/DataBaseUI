import React, { useCallback, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { open } from '@tauri-apps/plugin-dialog';
import { CiFloppyDisk } from 'react-icons/ci';
import { IoFlaskOutline } from 'react-icons/io5';
import { RiFolderOpenLine, RiShieldCheckLine } from 'react-icons/ri';
import {
    type ConnectionEnvironment,
    type Credential,
    type DbType,
    type DiagnosticStage,
    type SshAuthMethod,
    type SshKey,
    type TlsCertificate,
} from '../../types';
import { openErrorWindow, openVaultWindow } from '../../utils/windowManager';
import { DatabaseIcon } from '../common';
import { getEngineDefinition, supportsEngineCapability } from '../../features/connections/engineCapabilities';
import * as api from '../../api';
import styles from '../../styles/ConnectionWindow.module.css';

type CloudPreset = {
    id: string;
    provider: string;
    label: string;
    dbType: Exclude<DbType, 'sqlite'>;
    port: number;
    sslMode: string;
    hint: string;
};

const CLOUD_PRESETS: CloudPreset[] = [
    {
        id: 'aws-rds:postgres',
        provider: 'aws-rds',
        label: 'AWS RDS · PostgreSQL',
        dbType: 'postgres',
        port: 5432,
        sslMode: 'verify-full',
        hint: 'Use the RDS endpoint and optionally store the AWS CA bundle in the vault.',
    },
    {
        id: 'aws-rds:mysql',
        provider: 'aws-rds',
        label: 'AWS RDS · MySQL',
        dbType: 'mysql',
        port: 3306,
        sslMode: 'verify_identity',
        hint: 'Use the RDS endpoint and optionally store the AWS CA bundle in the vault.',
    },
    {
        id: 'cloud-sql:postgres',
        provider: 'cloud-sql',
        label: 'Google Cloud SQL · PostgreSQL',
        dbType: 'postgres',
        port: 5432,
        sslMode: 'verify-full',
        hint: 'Use a public/private IP or DNS name whose certificate identity matches.',
    },
    {
        id: 'cloud-sql:mysql',
        provider: 'cloud-sql',
        label: 'Google Cloud SQL · MySQL',
        dbType: 'mysql',
        port: 3306,
        sslMode: 'verify_identity',
        hint: 'Use a public/private IP or DNS name whose certificate identity matches.',
    },
    {
        id: 'azure:postgres',
        provider: 'azure',
        label: 'Azure Database · PostgreSQL',
        dbType: 'postgres',
        port: 5432,
        sslMode: 'verify-full',
        hint: 'Use the full Azure server hostname so certificate verification succeeds.',
    },
    {
        id: 'azure:mysql',
        provider: 'azure',
        label: 'Azure Database · MySQL',
        dbType: 'mysql',
        port: 3306,
        sslMode: 'verify_identity',
        hint: 'Use the full Azure server hostname so certificate verification succeeds.',
    },
    {
        id: 'neon:postgres',
        provider: 'neon',
        label: 'Neon · PostgreSQL',
        dbType: 'postgres',
        port: 5432,
        sslMode: 'verify-full',
        hint: 'Use the host and database from the Neon connection details; TLS identity checks stay enabled.',
    },
    {
        id: 'supabase:postgres',
        provider: 'supabase',
        label: 'Supabase · PostgreSQL',
        dbType: 'postgres',
        port: 5432,
        sslMode: 'verify-full',
        hint: 'Use the direct or pooler hostname from Supabase connection settings.',
    },
    {
        id: 'planetscale:mysql',
        provider: 'planetscale',
        label: 'PlanetScale · MySQL',
        dbType: 'mysql',
        port: 3306,
        sslMode: 'verify_identity',
        hint: 'Use the generated PlanetScale host and a dedicated vaulted credential.',
    },
    {
        id: 'aws-rds:mssql',
        provider: 'aws-rds',
        label: 'AWS RDS · SQL Server',
        dbType: 'mssql',
        port: 1433,
        sslMode: 'required',
        hint: 'Use the RDS endpoint and keep certificate verification enabled.',
    },
    {
        id: 'azure:mssql',
        provider: 'azure',
        label: 'Azure SQL Database',
        dbType: 'mssql',
        port: 1433,
        sslMode: 'required',
        hint: 'Use the complete *.database.windows.net server name and the target database.',
    },
    {
        id: 'aws-rds:oracle',
        provider: 'aws-rds',
        label: 'AWS RDS · Oracle',
        dbType: 'oracle',
        port: 1521,
        sslMode: 'required',
        hint: 'Enter the RDS Oracle service name and configure Oracle Net TLS in the installed client.',
    },
    {
        id: 'oracle-cloud:oracle',
        provider: 'oracle-cloud',
        label: 'Oracle Cloud Database',
        dbType: 'oracle',
        port: 1521,
        sslMode: 'required',
        hint: 'Enter the service name from the OCI connection details; wallet authentication remains a follow-up.',
    },
];

const inputStyle: React.CSSProperties = {
    width: '100%',
    padding: '0.68rem 0.75rem',
    border: '1px solid var(--border-color)',
    borderRadius: 6,
    background: 'var(--bg-tertiary)',
    color: 'var(--text-primary)',
    boxSizing: 'border-box',
};

const labelStyle: React.CSSProperties = {
    display: 'block',
    marginBottom: 5,
    color: 'var(--text-secondary)',
    fontSize: '0.8rem',
    fontWeight: 600,
};

const Section = ({ title, children }: { title: string; children: React.ReactNode }) => (
    <section
        style={{
            border: '1px solid var(--border-color)',
            borderRadius: 9,
            background: 'var(--bg-secondary)',
            padding: '1rem',
            marginBottom: '1rem',
        }}
    >
        <div style={{ fontSize: '0.9rem', fontWeight: 700, marginBottom: '0.85rem' }}>{title}</div>
        {children}
    </section>
);

const Field = ({ label, children }: { label: string; children: React.ReactNode }) => (
    <label style={{ display: 'block', flex: 1 }}>
        <span style={labelStyle}>{label}</span>
        {children}
    </label>
);

interface SelectOption {
    value: string;
    label: string;
    disabled?: boolean;
}

interface ThemedSelectProps {
    value: string;
    options: SelectOption[];
    onChange: (value: string) => void;
    ariaLabel: string;
    disabled?: boolean;
}

const ThemedSelect = ({ value, options, onChange, ariaLabel, disabled = false }: ThemedSelectProps) => {
    const triggerRef = useRef<HTMLButtonElement>(null);
    const menuRef = useRef<HTMLDivElement>(null);
    const [open, setOpen] = useState(false);
    const [activeIndex, setActiveIndex] = useState(0);
    const [menuStyle, setMenuStyle] = useState<React.CSSProperties>({});
    const selectedIndex = options.findIndex((option) => option.value === value);
    const selectedOption = options[selectedIndex] ?? options[0];

    const updateMenuPosition = useCallback(() => {
        const trigger = triggerRef.current;
        if (!trigger) return;
        const rect = trigger.getBoundingClientRect();
        const viewportPadding = 8;
        const estimatedHeight = Math.min(260, options.length * 42 + 10);
        const spaceBelow = window.innerHeight - rect.bottom - viewportPadding;
        const openAbove = spaceBelow < estimatedHeight && rect.top > spaceBelow;
        const top = openAbove
            ? Math.max(viewportPadding, rect.top - estimatedHeight - 4)
            : Math.min(rect.bottom + 4, window.innerHeight - viewportPadding);
        const width = Math.min(rect.width, window.innerWidth - viewportPadding * 2);
        const left = Math.min(
            Math.max(viewportPadding, rect.left),
            Math.max(viewportPadding, window.innerWidth - width - viewportPadding)
        );
        setMenuStyle({ top, left, width, maxHeight: estimatedHeight });
    }, [options.length]);

    useEffect(() => {
        if (!open) return;
        updateMenuPosition();
        const handleOutsidePointer = (event: PointerEvent) => {
            const target = event.target as Node;
            if (!triggerRef.current?.contains(target) && !menuRef.current?.contains(target)) {
                setOpen(false);
            }
        };
        const handleLayoutChange = () => updateMenuPosition();
        document.addEventListener('pointerdown', handleOutsidePointer);
        window.addEventListener('resize', handleLayoutChange);
        window.addEventListener('scroll', handleLayoutChange, true);
        return () => {
            document.removeEventListener('pointerdown', handleOutsidePointer);
            window.removeEventListener('resize', handleLayoutChange);
            window.removeEventListener('scroll', handleLayoutChange, true);
        };
    }, [open, updateMenuPosition]);

    useEffect(() => {
        if (open) setActiveIndex(Math.max(0, selectedIndex));
    }, [open, selectedIndex]);

    const moveActive = (direction: 1 | -1) => {
        if (options.length === 0) return;
        let next = activeIndex;
        for (let attempts = 0; attempts < options.length; attempts += 1) {
            next = (next + direction + options.length) % options.length;
            if (!options[next]?.disabled) {
                setActiveIndex(next);
                return;
            }
        }
    };

    const selectOption = (option: SelectOption) => {
        if (option.disabled) return;
        onChange(option.value);
        setOpen(false);
        triggerRef.current?.focus();
    };

    const menu = open
        ? createPortal(
              <div
                  ref={menuRef}
                  id={`${ariaLabel.replace(/\s+/g, '-').toLowerCase()}-options`}
                  className={styles.selectMenu}
                  style={menuStyle}
                  role="listbox"
                  aria-label={`${ariaLabel} options`}
              >
                  {options.map((option, index) => {
                      const selected = option.value === value;
                      return (
                          <button
                              key={option.value}
                              type="button"
                              role="option"
                              aria-selected={selected}
                              disabled={option.disabled}
                              className={`${styles.selectOption} ${index === activeIndex ? styles.selectOptionActive : ''} ${selected ? styles.selectOptionSelected : ''}`}
                              onMouseEnter={() => setActiveIndex(index)}
                              onClick={() => selectOption(option)}
                          >
                              <span className={styles.selectOptionLabel}>{option.label}</span>
                              {selected && <span className={styles.selectOptionCheck}>✓</span>}
                          </button>
                      );
                  })}
              </div>,
              document.body
          )
        : null;

    return (
        <div className={styles.selectRoot}>
            <button
                ref={triggerRef}
                type="button"
                role="combobox"
                aria-label={ariaLabel}
                aria-expanded={open}
                aria-haspopup="listbox"
                aria-controls={`${ariaLabel.replace(/\s+/g, '-').toLowerCase()}-options`}
                disabled={disabled}
                className={`${styles.selectTrigger} ${disabled ? styles.selectTriggerDisabled : ''}`}
                onClick={() => {
                    if (!disabled) setOpen((current) => !current);
                }}
                onKeyDown={(event) => {
                    if (disabled) return;
                    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
                        event.preventDefault();
                        if (!open) setOpen(true);
                        else moveActive(event.key === 'ArrowDown' ? 1 : -1);
                    } else if (event.key === 'Enter' || event.key === ' ') {
                        event.preventDefault();
                        if (open && options[activeIndex]) selectOption(options[activeIndex]);
                        else setOpen(true);
                    } else if (event.key === 'Escape') {
                        setOpen(false);
                    } else if (event.key === 'Tab') {
                        setOpen(false);
                    }
                }}
            >
                <span className={styles.selectValue}>{selectedOption?.label ?? 'Select an option'}</span>
                <span className={`${styles.selectChevron} ${open ? styles.selectChevronOpen : ''}`} aria-hidden="true">
                    ▾
                </span>
            </button>
            {menu}
        </div>
    );
};

const boundedNumber = (raw: string, min: number, max: number, setter: (value: number) => void) => {
    if (!/^\d*$/.test(raw)) return;
    if (!raw) return setter(min);
    setter(Math.min(max, Math.max(min, Number(raw))));
};

export const ConnectionWindow: React.FC = () => {
    const connectionId = new URLSearchParams(window.location.search).get('id');
    const [dbType, setDbType] = useState<DbType>('mysql');
    const [name, setName] = useState('');
    const [host, setHost] = useState('localhost');
    const [port, setPort] = useState(3306);
    const [databaseName, setDatabaseName] = useState('');
    const [credentialId, setCredentialId] = useState('');
    const [sslMode, setSslMode] = useState('preferred');
    const [tlsCertificateId, setTlsCertificateId] = useState('');
    const [cloudPresetId, setCloudPresetId] = useState('');
    const [cloudProvider, setCloudProvider] = useState<string | undefined>();
    const [environment, setEnvironment] = useState<ConnectionEnvironment>('development');
    const [readOnly, setReadOnly] = useState(false);

    const [sshEnabled, setSshEnabled] = useState(false);
    const [sshHost, setSshHost] = useState('');
    const [sshPort, setSshPort] = useState(22);
    const [sshUsername, setSshUsername] = useState('');
    const [sshKeyId, setSshKeyId] = useState('');
    const [sshAuthMethod, setSshAuthMethod] = useState<SshAuthMethod>('key');
    const [sshHostKeyPolicy, setSshHostKeyPolicy] = useState<'strict' | 'accept-new'>('strict');

    const [connectTimeoutSeconds, setConnectTimeoutSeconds] = useState(15);
    const [queryTimeoutSeconds, setQueryTimeoutSeconds] = useState(120);
    const [queryRowLimit, setQueryRowLimit] = useState(10_000);
    const [queryResultLimitMb, setQueryResultLimitMb] = useState(10);
    const [idleTimeoutSeconds, setIdleTimeoutSeconds] = useState(600);
    const [sshTimeoutSeconds, setSshTimeoutSeconds] = useState(10);

    const [credentials, setCredentials] = useState<Credential[]>([]);
    const [sshKeys, setSshKeys] = useState<SshKey[]>([]);
    const [tlsCertificates, setTlsCertificates] = useState<TlsCertificate[]>([]);
    const [diagnostics, setDiagnostics] = useState<DiagnosticStage[]>([]);
    const [isTesting, setIsTesting] = useState(false);
    const [diagnosticId, setDiagnosticId] = useState<string | null>(null);
    const [isSaving, setIsSaving] = useState(false);
    const [testSuccess, setTestSuccess] = useState<boolean | null>(null);

    const engine = getEngineDefinition(dbType);
    const tlsModes = engine.tlsModes;

    const refreshVaultItems = useCallback(async () => {
        const [credentialItems, keyItems, tlsItems] = await Promise.all([
            api.listCredentials(),
            api.listSshKeys(),
            api.listTlsCertificates(),
        ]);
        setCredentials(credentialItems);
        setSshKeys(keyItems);
        setTlsCertificates(tlsItems);
    }, []);

    useEffect(() => {
        void refreshVaultItems().catch(console.error);
        const unlisten = listen('vault-changed', () => void refreshVaultItems().catch(console.error));
        const onFocus = () => void refreshVaultItems().catch(console.error);
        window.addEventListener('focus', onFocus);
        return () => {
            unlisten.then((dispose) => dispose());
            window.removeEventListener('focus', onFocus);
        };
    }, [refreshVaultItems]);

    useEffect(() => {
        if (!connectionId) return;
        void api
            .listConnections()
            .then((connections) => {
                const connection = connections.find((item) => item.id === Number(connectionId));
                if (!connection) throw new Error('Connection not found');
                setDbType(connection.db_type);
                setName(connection.name);
                setHost(connection.host);
                setPort(connection.port);
                setDatabaseName(connection.database_name ?? '');
                setCredentialId(connection.credential_id ?? '');
                setSslMode(connection.ssl_mode ?? getEngineDefinition(connection.db_type).tlsModes[0]?.value ?? '');
                setTlsCertificateId(connection.tls_certificate_id ?? '');
                setSshEnabled(Boolean(connection.ssh_enabled));
                setSshHost(connection.ssh_host ?? '');
                setSshPort(connection.ssh_port ?? 22);
                setSshUsername(connection.ssh_username ?? '');
                setSshKeyId(connection.ssh_key_id ?? '');
                setSshAuthMethod(connection.ssh_auth_method ?? 'key');
                setSshHostKeyPolicy(connection.ssh_host_key_policy ?? 'strict');
                setEnvironment(connection.environment ?? 'development');
                setReadOnly(Boolean(connection.read_only));
                setConnectTimeoutSeconds(connection.connect_timeout_seconds ?? 15);
                setQueryTimeoutSeconds(connection.query_timeout_seconds ?? 120);
                setQueryRowLimit(connection.query_row_limit ?? 10_000);
                setQueryResultLimitMb(
                    Math.round((connection.query_result_limit_bytes ?? 10 * 1024 * 1024) / (1024 * 1024))
                );
                setIdleTimeoutSeconds(connection.idle_timeout_seconds ?? 600);
                setSshTimeoutSeconds(connection.ssh_timeout_seconds ?? 10);
                setCloudProvider(connection.cloud_provider);
                const matchingPreset = CLOUD_PRESETS.find(
                    (preset) => preset.provider === connection.cloud_provider && preset.dbType === connection.db_type
                );
                setCloudPresetId(matchingPreset?.id ?? '');
            })
            .catch((error) => openErrorWindow('Load Failed', String(error)));
    }, [connectionId]);

    const resetStatus = () => {
        setTestSuccess(null);
        setDiagnostics([]);
    };

    const changeDatabaseType = (type: DbType) => {
        const nextEngine = getEngineDefinition(type);
        setDbType(type);
        setCloudPresetId('');
        setCloudProvider(undefined);
        setPort(nextEngine.defaultPort);
        setSslMode(nextEngine.tlsModes[0]?.value ?? '');
        if (!nextEngine.capabilities.tlsCertificates) {
            setTlsCertificateId('');
        }
        if (!nextEngine.capabilities.sshTunnel) {
            setSshEnabled(false);
        }
        resetStatus();
    };

    const applyCloudPreset = (id: string) => {
        setCloudPresetId(id);
        const preset = CLOUD_PRESETS.find((item) => item.id === id);
        if (!preset) {
            setCloudProvider(undefined);
            return;
        }
        setCloudProvider(preset.provider);
        setDbType(preset.dbType);
        setPort(preset.port);
        setSslMode(preset.sslMode);
        if (host === 'localhost') setHost('');
        resetStatus();
    };

    const payload = () => ({
        dbType,
        host,
        port,
        databaseName: databaseName || null,
        credentialId: credentialId || null,
        sslMode: dbType === 'sqlite' ? null : sslMode || null,
        tlsCertificateId: dbType === 'sqlite' ? null : tlsCertificateId || null,
        sshEnabled: dbType === 'sqlite' ? false : sshEnabled,
        sshHost: sshEnabled ? sshHost || null : null,
        sshPort: sshEnabled ? sshPort : null,
        sshUsername: sshEnabled ? sshUsername || null : null,
        sshKeyId: sshEnabled && sshAuthMethod === 'key' ? sshKeyId || null : null,
        sshHostKeyPolicy: sshEnabled ? sshHostKeyPolicy : null,
        sshAuthMethod,
        environment,
        readOnly,
        connectTimeoutSeconds,
        queryTimeoutSeconds,
        queryRowLimit,
        queryResultLimitBytes: queryResultLimitMb * 1024 * 1024,
        idleTimeoutSeconds,
        sshTimeoutSeconds,
        cloudProvider: cloudProvider ?? null,
    });

    const handleTestConnection = async () => {
        if (isTesting && diagnosticId) {
            await api.cancelConnectionDiagnostics(diagnosticId).catch(() => undefined);
            return;
        }
        const nextDiagnosticId = crypto.randomUUID();
        setDiagnosticId(nextDiagnosticId);
        setIsTesting(true);
        setTestSuccess(null);
        setDiagnostics([]);
        try {
            const result = await api.diagnoseConnectionConfig(nextDiagnosticId, payload());
            setDiagnostics(result);
            setTestSuccess(!result.some((stage) => stage.status === 'failed'));
        } catch (error) {
            setTestSuccess(false);
            openErrorWindow(
                'Diagnostics Failed',
                typeof error === 'string' ? error : 'Unable to run connection diagnostics'
            );
        } finally {
            setDiagnosticId(null);
            setIsTesting(false);
        }
    };

    const handleSave = async () => {
        if (!name.trim() || !host.trim()) {
            return openErrorWindow('Validation Error', 'Connection name and database host/path are required.');
        }
        if (sshEnabled && (!sshHost.trim() || !sshUsername.trim() || (sshAuthMethod === 'key' && !sshKeyId))) {
            return openErrorWindow(
                'Validation Error',
                'SSH host, username, and the selected authentication method are required.'
            );
        }
        if (environment === 'production' && !readOnly) {
            const confirmation = window.prompt(
                `This profile permits writes to production.\n\nType ${name.trim()} to save:`
            );
            if (confirmation !== name.trim()) {
                return openErrorWindow(
                    'Production Write Guard',
                    'Connection name did not match. The writable production profile was not saved.'
                );
            }
        }
        setIsSaving(true);
        try {
            if (connectionId) {
                await api.updateConnectionProfile(Number(connectionId), name.trim(), payload());
            } else {
                await api.saveConnectionProfile(name.trim(), payload());
            }
            await getCurrentWindow().close();
        } catch (error) {
            openErrorWindow('Save Failed', typeof error === 'string' ? error : 'Failed to save connection');
        } finally {
            setIsSaving(false);
        }
    };

    const presetHint = CLOUD_PRESETS.find((item) => item.id === cloudPresetId)?.hint;

    return (
        <div
            style={{
                height: '100vh',
                background: 'var(--bg-primary)',
                color: 'var(--text-primary)',
                display: 'flex',
                flexDirection: 'column',
                fontFamily: 'Inter, system-ui, sans-serif',
            }}
        >
            <header style={{ padding: '1.1rem 1.5rem', borderBottom: '1px solid var(--border-color)' }}>
                <h2 style={{ margin: 0, fontSize: '1.15rem' }}>
                    {connectionId ? 'Edit Connection' : 'New Secure Connection'}
                </h2>
                <div style={{ color: 'var(--text-tertiary)', fontSize: '0.78rem', marginTop: 4 }}>
                    Secrets stay in the operating-system vault; connection profiles contain metadata only.
                </div>
            </header>

            <main style={{ flex: 1, overflowY: 'auto', padding: '1.25rem 1.5rem' }}>
                <Section title="Target and safety">
                    <div
                        style={{
                            display: 'grid',
                            gridTemplateColumns: 'repeat(5, minmax(0, 1fr))',
                            gap: 8,
                            marginBottom: '0.9rem',
                        }}
                    >
                        {(Object.keys({ mysql: 1, postgres: 1, sqlite: 1, mssql: 1, oracle: 1 }) as DbType[]).map(
                            (type) => (
                                <button
                                    key={type}
                                    type="button"
                                    onClick={() => changeDatabaseType(type)}
                                    style={{
                                        flex: 1,
                                        border: `2px solid ${dbType === type ? 'var(--accent-primary)' : 'var(--border-color)'}`,
                                        borderRadius: 8,
                                        background:
                                            dbType === type
                                                ? 'color-mix(in srgb, var(--accent-primary) 12%, transparent)'
                                                : 'var(--bg-tertiary)',
                                        color: 'var(--text-primary)',
                                        padding: 10,
                                        cursor: 'pointer',
                                    }}
                                >
                                    <DatabaseIcon dbType={type} size={27} />
                                    <div style={{ fontSize: '0.75rem', marginTop: 3 }}>
                                        {getEngineDefinition(type).shortLabel}
                                    </div>
                                </button>
                            )
                        )}
                    </div>
                    {dbType !== 'sqlite' && (
                        <Field label="Cloud preset (optional)">
                            <ThemedSelect
                                value={cloudPresetId}
                                ariaLabel="Cloud preset"
                                onChange={applyCloudPreset}
                                options={[
                                    { value: '', label: 'Custom / self-hosted' },
                                    ...CLOUD_PRESETS.filter((preset) => preset.dbType === dbType).map((preset) => ({
                                        value: preset.id,
                                        label: preset.label,
                                    })),
                                ]}
                            />
                        </Field>
                    )}
                    {presetHint && (
                        <div style={{ marginTop: 7, color: 'var(--text-tertiary)', fontSize: '0.76rem' }}>
                            {presetHint}
                        </div>
                    )}
                    {engine.runtimeRequirement && (
                        <div
                            style={{
                                marginTop: 8,
                                padding: '0.65rem 0.75rem',
                                borderRadius: 6,
                                background: 'color-mix(in srgb, var(--accent-primary) 10%, transparent)',
                                color: 'var(--text-secondary)',
                                fontSize: '0.76rem',
                            }}
                        >
                            <strong>{engine.shortLabel} runtime:</strong> {engine.runtimeRequirement}
                        </div>
                    )}
                    <div style={{ display: 'flex', gap: 12, marginTop: '0.9rem' }}>
                        <Field label="Connection name">
                            <input
                                style={inputStyle}
                                value={name}
                                maxLength={128}
                                onChange={(event) => {
                                    setName(event.target.value);
                                    resetStatus();
                                }}
                                placeholder="Production reporting (read-only)"
                            />
                        </Field>
                        <Field label="Environment">
                            <ThemedSelect
                                value={environment}
                                ariaLabel="Environment"
                                options={[
                                    { value: 'development', label: 'Development' },
                                    { value: 'test', label: 'Test' },
                                    { value: 'staging', label: 'Staging' },
                                    { value: 'production', label: 'Production' },
                                ]}
                                onChange={(nextValue) => {
                                    setEnvironment(nextValue as ConnectionEnvironment);
                                    resetStatus();
                                }}
                            />
                        </Field>
                    </div>
                    <label
                        style={{
                            display: 'flex',
                            alignItems: 'center',
                            gap: 8,
                            marginTop: '0.9rem',
                            cursor: 'pointer',
                            padding: 9,
                            borderRadius: 6,
                            background: readOnly ? 'rgba(34,197,94,.12)' : 'var(--bg-tertiary)',
                        }}
                    >
                        <input
                            type="checkbox"
                            checked={readOnly}
                            onChange={(event) => {
                                setReadOnly(event.target.checked);
                                resetStatus();
                            }}
                        />
                        <span>
                            <strong>Read-only connection</strong>
                            <small style={{ display: 'block', color: 'var(--text-tertiary)', marginTop: 2 }}>
                                Enforced in the UI boundary, backend command layer, and database session.
                            </small>
                        </span>
                    </label>
                </Section>

                <Section title="Database endpoint">
                    {dbType === 'sqlite' ? (
                        <Field label="SQLite database file">
                            <div style={{ display: 'flex', gap: 8 }}>
                                <input
                                    style={inputStyle}
                                    value={host}
                                    onChange={(event) => {
                                        setHost(event.target.value);
                                        resetStatus();
                                    }}
                                    placeholder="/path/to/database.db"
                                />
                                <button
                                    type="button"
                                    style={{
                                        ...inputStyle,
                                        width: 'auto',
                                        cursor: 'pointer',
                                        display: 'flex',
                                        alignItems: 'center',
                                        gap: 6,
                                    }}
                                    onClick={async () => {
                                        const selected = await open({
                                            multiple: false,
                                            filters: [
                                                { name: 'SQLite database', extensions: ['db', 'sqlite', 'sqlite3'] },
                                            ],
                                        });
                                        if (selected) setHost(selected as string);
                                    }}
                                >
                                    <RiFolderOpenLine /> Browse
                                </button>
                            </div>
                        </Field>
                    ) : (
                        <>
                            <div style={{ display: 'flex', gap: 12 }}>
                                <Field label="Host">
                                    <input
                                        style={inputStyle}
                                        value={host}
                                        maxLength={253}
                                        onChange={(event) => {
                                            setHost(event.target.value);
                                            resetStatus();
                                        }}
                                        placeholder="db.example.com"
                                    />
                                </Field>
                                <Field label="Port">
                                    <input
                                        style={inputStyle}
                                        type="number"
                                        min={1}
                                        max={65535}
                                        value={port}
                                        onChange={(event) => boundedNumber(event.target.value, 1, 65535, setPort)}
                                    />
                                </Field>
                            </div>
                            <div style={{ marginTop: '0.85rem' }}>
                                <Field
                                    label={`${engine.databaseFieldLabel}${dbType === 'oracle' ? '' : ' (optional)'}`}
                                >
                                    <input
                                        style={inputStyle}
                                        value={databaseName}
                                        maxLength={256}
                                        onChange={(event) => {
                                            setDatabaseName(event.target.value);
                                            resetStatus();
                                        }}
                                        placeholder={engine.databasePlaceholder}
                                    />
                                </Field>
                            </div>
                        </>
                    )}
                </Section>

                {dbType !== 'sqlite' && (
                    <Section title="Authentication and TLS">
                        <div style={{ display: 'flex', gap: 12 }}>
                            <Field label="Database credential">
                                <ThemedSelect
                                    value={credentialId}
                                    ariaLabel="Database credential"
                                    options={[
                                        { value: '', label: 'Prompt when connecting' },
                                        ...credentials.map((credential) => ({
                                            value: credential.id,
                                            label: `${credential.name} · ${credential.username}`,
                                        })),
                                    ]}
                                    onChange={(nextValue) => {
                                        setCredentialId(nextValue);
                                        resetStatus();
                                    }}
                                />
                            </Field>
                            <Field label="TLS verification">
                                <ThemedSelect
                                    value={sslMode}
                                    ariaLabel="TLS verification"
                                    options={tlsModes.map((mode) => ({ value: mode.value, label: mode.label }))}
                                    onChange={(nextValue) => {
                                        setSslMode(nextValue);
                                        setCloudProvider(undefined);
                                        setCloudPresetId('');
                                        resetStatus();
                                    }}
                                />
                            </Field>
                        </div>
                        <div style={{ display: 'flex', gap: 12, marginTop: '0.85rem' }}>
                            <Field label="TLS certificate profile (optional)">
                                <ThemedSelect
                                    value={tlsCertificateId}
                                    disabled={!supportsEngineCapability(dbType, 'tlsCertificates')}
                                    ariaLabel="TLS certificate profile"
                                    options={[
                                        {
                                            value: '',
                                            label: supportsEngineCapability(dbType, 'tlsCertificates')
                                                ? 'System trust store / no client certificate'
                                                : 'Use the engine/system trust configuration',
                                        },
                                        ...tlsCertificates.map((profile) => ({
                                            value: profile.id,
                                            label: `${profile.name}${profile.has_client_key ? ' · mTLS' : ''}`,
                                        })),
                                    ]}
                                    onChange={(nextValue) => {
                                        setTlsCertificateId(nextValue);
                                        resetStatus();
                                    }}
                                />
                            </Field>
                            <button
                                type="button"
                                onClick={() => void openVaultWindow()}
                                style={{ ...inputStyle, width: 'auto', alignSelf: 'flex-end', cursor: 'pointer' }}
                            >
                                Manage vault
                            </button>
                        </div>
                    </Section>
                )}

                {dbType !== 'sqlite' && (
                    <Section title="SSH tunnel">
                        <label style={{ display: 'flex', gap: 8, alignItems: 'center', cursor: 'pointer' }}>
                            <input
                                type="checkbox"
                                checked={sshEnabled}
                                onChange={(event) => {
                                    setSshEnabled(event.target.checked);
                                    resetStatus();
                                }}
                            />
                            <strong>Connect through OpenSSH</strong>
                        </label>
                        {sshEnabled && (
                            <div style={{ marginTop: '0.9rem' }}>
                                <div style={{ display: 'flex', gap: 12 }}>
                                    <Field label="SSH host">
                                        <input
                                            style={inputStyle}
                                            value={sshHost}
                                            onChange={(event) => {
                                                setSshHost(event.target.value);
                                                resetStatus();
                                            }}
                                            placeholder="bastion.example.com"
                                        />
                                    </Field>
                                    <Field label="SSH port">
                                        <input
                                            style={inputStyle}
                                            type="number"
                                            min={1}
                                            max={65535}
                                            value={sshPort}
                                            onChange={(event) =>
                                                boundedNumber(event.target.value, 1, 65535, setSshPort)
                                            }
                                        />
                                    </Field>
                                    <Field label="SSH username">
                                        <input
                                            style={inputStyle}
                                            value={sshUsername}
                                            onChange={(event) => {
                                                setSshUsername(event.target.value);
                                                resetStatus();
                                            }}
                                            placeholder="deploy"
                                        />
                                    </Field>
                                </div>
                                <div style={{ display: 'flex', gap: 12, marginTop: '0.85rem' }}>
                                    <Field label="Authentication">
                                        <ThemedSelect
                                            value={sshAuthMethod}
                                            ariaLabel="SSH authentication"
                                            options={[
                                                { value: 'key', label: 'Vaulted private key' },
                                                { value: 'agent', label: 'ssh-agent / Pageant' },
                                            ]}
                                            onChange={(nextValue) => {
                                                setSshAuthMethod(nextValue as SshAuthMethod);
                                                resetStatus();
                                            }}
                                        />
                                    </Field>
                                    {sshAuthMethod === 'key' && (
                                        <Field label="Private key">
                                            <ThemedSelect
                                                value={sshKeyId}
                                                ariaLabel="SSH private key"
                                                options={[
                                                    { value: '', label: 'Select a vaulted key' },
                                                    ...sshKeys.map((key) => ({
                                                        value: key.id,
                                                        label: `${key.name}${key.is_encrypted ? ' · encrypted' : ''}`,
                                                    })),
                                                ]}
                                                onChange={(nextValue) => {
                                                    setSshKeyId(nextValue);
                                                    resetStatus();
                                                }}
                                            />
                                        </Field>
                                    )}
                                    <Field label="Host-key policy">
                                        <ThemedSelect
                                            value={sshHostKeyPolicy}
                                            ariaLabel="SSH host-key policy"
                                            options={[
                                                { value: 'strict', label: 'Strict (recommended)' },
                                                { value: 'accept-new', label: 'Trust first use; reject changes' },
                                            ]}
                                            onChange={(nextValue) => {
                                                setSshHostKeyPolicy(nextValue as 'strict' | 'accept-new');
                                                resetStatus();
                                            }}
                                        />
                                    </Field>
                                </div>
                                <div style={{ color: 'var(--text-tertiary)', fontSize: '0.75rem', marginTop: 8 }}>
                                    Password authentication is disabled. Encrypted key passphrases are fetched by a
                                    one-shot askpass helper directly from the OS vault.
                                </div>
                            </div>
                        )}
                    </Section>
                )}

                <Section title="Query and connection budgets">
                    <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, minmax(110px, 1fr))', gap: 12 }}>
                        <Field label="Connect (seconds)">
                            <input
                                style={inputStyle}
                                type="number"
                                min={3}
                                max={120}
                                value={connectTimeoutSeconds}
                                onChange={(event) =>
                                    boundedNumber(event.target.value, 3, 120, setConnectTimeoutSeconds)
                                }
                            />
                        </Field>
                        <Field label="Query (seconds)">
                            <input
                                style={inputStyle}
                                type="number"
                                min={1}
                                max={3600}
                                value={queryTimeoutSeconds}
                                onChange={(event) => boundedNumber(event.target.value, 1, 3600, setQueryTimeoutSeconds)}
                            />
                        </Field>
                        <Field label="Maximum result rows">
                            <input
                                style={inputStyle}
                                type="number"
                                min={100}
                                max={100000}
                                value={queryRowLimit}
                                onChange={(event) => boundedNumber(event.target.value, 100, 100000, setQueryRowLimit)}
                            />
                        </Field>
                        <Field label="Maximum result (MiB)">
                            <input
                                style={inputStyle}
                                type="number"
                                min={1}
                                max={100}
                                value={queryResultLimitMb}
                                onChange={(event) => boundedNumber(event.target.value, 1, 100, setQueryResultLimitMb)}
                            />
                        </Field>
                        <Field label="Idle pool (seconds)">
                            <input
                                style={inputStyle}
                                type="number"
                                min={30}
                                max={86400}
                                value={idleTimeoutSeconds}
                                onChange={(event) =>
                                    boundedNumber(event.target.value, 30, 86400, setIdleTimeoutSeconds)
                                }
                            />
                        </Field>
                        <Field label="SSH (seconds)">
                            <input
                                style={inputStyle}
                                type="number"
                                min={3}
                                max={120}
                                value={sshTimeoutSeconds}
                                onChange={(event) => boundedNumber(event.target.value, 3, 120, setSshTimeoutSeconds)}
                            />
                        </Field>
                    </div>
                    <div style={{ color: 'var(--text-tertiary)', fontSize: '0.75rem', marginTop: 8 }}>
                        Budgets apply independently to every raw query. A one-time relaxed run still has a hard
                        15-minute, 100,000-row, and 100 MiB safety ceiling.
                    </div>
                </Section>

                {diagnostics.length > 0 && (
                    <Section title="Connection diagnostics">
                        <div style={{ display: 'grid', gap: 7 }}>
                            {diagnostics.map((stage) => (
                                <div
                                    key={stage.stage}
                                    style={{
                                        display: 'grid',
                                        gridTemplateColumns: '22px 170px 1fr auto',
                                        gap: 8,
                                        alignItems: 'start',
                                        fontSize: '0.78rem',
                                        padding: 7,
                                        borderRadius: 5,
                                        background: 'var(--bg-tertiary)',
                                    }}
                                >
                                    <span
                                        style={{
                                            color:
                                                stage.status === 'passed'
                                                    ? '#22c55e'
                                                    : stage.status === 'failed'
                                                      ? '#ef4444'
                                                      : '#f59e0b',
                                        }}
                                    >
                                        {stage.status === 'passed'
                                            ? '●'
                                            : stage.status === 'failed'
                                              ? '×'
                                              : stage.status === 'cancelled'
                                                ? '■'
                                                : '!'}
                                    </span>
                                    <strong>{stage.stage}</strong>
                                    <span style={{ color: 'var(--text-secondary)' }}>
                                        {stage.message}
                                        {stage.recovery && (
                                            <span
                                                style={{
                                                    display: 'block',
                                                    color: 'var(--text-tertiary)',
                                                    marginTop: 3,
                                                }}
                                            >
                                                {stage.recovery}
                                            </span>
                                        )}
                                    </span>
                                    <span style={{ color: 'var(--text-tertiary)' }}>
                                        {stage.duration_ms ? `${stage.duration_ms} ms` : ''}
                                    </span>
                                </div>
                            ))}
                        </div>
                    </Section>
                )}
            </main>

            <footer
                style={{
                    display: 'flex',
                    gap: 10,
                    padding: '0.9rem 1.5rem',
                    borderTop: '1px solid var(--border-color)',
                    background: 'var(--bg-secondary)',
                }}
            >
                <button
                    type="button"
                    onClick={handleTestConnection}
                    style={{
                        ...inputStyle,
                        width: 'auto',
                        minWidth: 175,
                        cursor: 'pointer',
                        borderColor: isTesting
                            ? '#d97706'
                            : testSuccess
                              ? '#22c55e'
                              : testSuccess === false
                                ? '#ef4444'
                                : 'var(--border-color)',
                        display: 'flex',
                        gap: 7,
                        justifyContent: 'center',
                        alignItems: 'center',
                    }}
                >
                    {isTesting ? (
                        <>
                            <IoFlaskOutline /> Cancel diagnostics
                        </>
                    ) : testSuccess ? (
                        <>
                            <RiShieldCheckLine /> Checks passed
                        </>
                    ) : (
                        <>
                            <IoFlaskOutline /> Test & diagnose
                        </>
                    )}
                </button>
                <div style={{ flex: 1 }} />
                <button
                    type="button"
                    onClick={() => void getCurrentWindow().close()}
                    style={{ ...inputStyle, width: 'auto', cursor: 'pointer' }}
                >
                    Cancel
                </button>
                <button
                    type="button"
                    onClick={handleSave}
                    disabled={isSaving}
                    style={{
                        ...inputStyle,
                        width: 'auto',
                        minWidth: 120,
                        border: 0,
                        background: 'var(--accent-primary)',
                        color: '#fff',
                        cursor: isSaving ? 'wait' : 'pointer',
                        display: 'flex',
                        gap: 7,
                        alignItems: 'center',
                        justifyContent: 'center',
                    }}
                >
                    <CiFloppyDisk size={18} /> {isSaving ? 'Saving…' : 'Save'}
                </button>
            </footer>
        </div>
    );
};
