import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { open } from '@tauri-apps/plugin-dialog';
import { BiLogoPostgresql } from 'react-icons/bi';
import { DiMysql } from 'react-icons/di';
import { SiSqlite } from 'react-icons/si';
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
import * as api from '../../api';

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

    const tlsModes = useMemo(
        () =>
            dbType === 'postgres'
                ? [
                      ['disable', 'Disabled'],
                      ['prefer', 'Prefer encrypted'],
                      ['require', 'Require encryption'],
                      ['verify-ca', 'Verify certificate authority'],
                      ['verify-full', 'Verify CA + hostname'],
                  ]
                : [
                      ['disabled', 'Disabled'],
                      ['preferred', 'Prefer encrypted'],
                      ['required', 'Require encryption'],
                      ['verify_ca', 'Verify certificate authority'],
                      ['verify_identity', 'Verify CA + hostname'],
                  ],
        [dbType]
    );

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
                setSslMode(connection.ssl_mode ?? (connection.db_type === 'postgres' ? 'prefer' : 'preferred'));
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
        setDbType(type);
        setCloudPresetId('');
        setCloudProvider(undefined);
        setPort(type === 'postgres' ? 5432 : type === 'mysql' ? 3306 : 0);
        setSslMode(type === 'postgres' ? 'prefer' : type === 'mysql' ? 'preferred' : '');
        if (type === 'sqlite') {
            setTlsCertificateId('');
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
                    <div style={{ display: 'flex', gap: 8, marginBottom: '0.9rem' }}>
                        {(['mysql', 'postgres', 'sqlite'] as DbType[]).map((type) => (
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
                                {type === 'mysql' ? (
                                    <DiMysql size={28} />
                                ) : type === 'postgres' ? (
                                    <BiLogoPostgresql size={28} />
                                ) : (
                                    <SiSqlite size={25} />
                                )}
                                <div style={{ fontSize: '0.75rem', marginTop: 3 }}>
                                    {type === 'postgres' ? 'PostgreSQL' : type === 'mysql' ? 'MySQL' : 'SQLite'}
                                </div>
                            </button>
                        ))}
                    </div>
                    {dbType !== 'sqlite' && (
                        <Field label="Cloud preset (optional)">
                            <select
                                style={inputStyle}
                                value={cloudPresetId}
                                onChange={(event) => applyCloudPreset(event.target.value)}
                            >
                                <option value="">Custom / self-hosted</option>
                                {CLOUD_PRESETS.map((preset) => (
                                    <option key={preset.id} value={preset.id}>
                                        {preset.label}
                                    </option>
                                ))}
                            </select>
                        </Field>
                    )}
                    {presetHint && (
                        <div style={{ marginTop: 7, color: 'var(--text-tertiary)', fontSize: '0.76rem' }}>
                            {presetHint}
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
                            <select
                                style={inputStyle}
                                value={environment}
                                onChange={(event) => {
                                    setEnvironment(event.target.value as ConnectionEnvironment);
                                    resetStatus();
                                }}
                            >
                                <option value="development">Development</option>
                                <option value="test">Test</option>
                                <option value="staging">Staging</option>
                                <option value="production">Production</option>
                            </select>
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
                                <Field label="Database name (optional)">
                                    <input
                                        style={inputStyle}
                                        value={databaseName}
                                        maxLength={256}
                                        onChange={(event) => {
                                            setDatabaseName(event.target.value);
                                            resetStatus();
                                        }}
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
                                <select
                                    style={inputStyle}
                                    value={credentialId}
                                    onChange={(event) => {
                                        setCredentialId(event.target.value);
                                        resetStatus();
                                    }}
                                >
                                    <option value="">Prompt when connecting</option>
                                    {credentials.map((credential) => (
                                        <option key={credential.id} value={credential.id}>
                                            {credential.name} · {credential.username}
                                        </option>
                                    ))}
                                </select>
                            </Field>
                            <Field label="TLS verification">
                                <select
                                    style={inputStyle}
                                    value={sslMode}
                                    onChange={(event) => {
                                        setSslMode(event.target.value);
                                        setCloudProvider(undefined);
                                        setCloudPresetId('');
                                        resetStatus();
                                    }}
                                >
                                    {tlsModes.map(([value, label]) => (
                                        <option key={value} value={value}>
                                            {label}
                                        </option>
                                    ))}
                                </select>
                            </Field>
                        </div>
                        <div style={{ display: 'flex', gap: 12, marginTop: '0.85rem' }}>
                            <Field label="TLS certificate profile (optional)">
                                <select
                                    style={inputStyle}
                                    value={tlsCertificateId}
                                    onChange={(event) => {
                                        setTlsCertificateId(event.target.value);
                                        resetStatus();
                                    }}
                                >
                                    <option value="">System trust store / no client certificate</option>
                                    {tlsCertificates.map((profile) => (
                                        <option key={profile.id} value={profile.id}>
                                            {profile.name}
                                            {profile.has_client_key ? ' · mTLS' : ''}
                                        </option>
                                    ))}
                                </select>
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
                                        <select
                                            style={inputStyle}
                                            value={sshAuthMethod}
                                            onChange={(event) => {
                                                setSshAuthMethod(event.target.value as SshAuthMethod);
                                                resetStatus();
                                            }}
                                        >
                                            <option value="key">Vaulted private key</option>
                                            <option value="agent">ssh-agent / Pageant</option>
                                        </select>
                                    </Field>
                                    {sshAuthMethod === 'key' && (
                                        <Field label="Private key">
                                            <select
                                                style={inputStyle}
                                                value={sshKeyId}
                                                onChange={(event) => {
                                                    setSshKeyId(event.target.value);
                                                    resetStatus();
                                                }}
                                            >
                                                <option value="">Select a vaulted key</option>
                                                {sshKeys.map((key) => (
                                                    <option key={key.id} value={key.id}>
                                                        {key.name}
                                                        {key.is_encrypted ? ' · encrypted' : ''}
                                                    </option>
                                                ))}
                                            </select>
                                        </Field>
                                    )}
                                    <Field label="Host-key policy">
                                        <select
                                            style={inputStyle}
                                            value={sshHostKeyPolicy}
                                            onChange={(event) => {
                                                setSshHostKeyPolicy(event.target.value as 'strict' | 'accept-new');
                                                resetStatus();
                                            }}
                                        >
                                            <option value="strict">Strict (recommended)</option>
                                            <option value="accept-new">Trust first use; reject changes</option>
                                        </select>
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
