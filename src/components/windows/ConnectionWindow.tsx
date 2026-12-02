import React, { useCallback, useEffect, useState } from 'react';
import { typedConfirmDialog } from '../common/dialogService';
import {
    isTransactionPooler,
    parseConnectionUrl,
    supabaseEndpoint,
    supabaseProjectRef,
} from '../../features/connections/connectionUrl';
import helperStyles from '../../styles/ConnectionHelpers.module.css';
import styles from '../../styles/ConnectionWindow.module.css';
import { SupabaseGuide } from './SupabaseGuide';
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
import { DatabaseIcon, ThemedSelect } from '../common';
import { getEngineDefinition, supportsEngineCapability } from '../../features/connections/engineCapabilities';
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
        hint: 'Paste the connection string from Supabase → Connect, or enter the direct or pooler host. Full TLS verification needs Supabase’s CA certificate in the vault.',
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

const Section = ({ title, children }: { title: string; children: React.ReactNode }) => (
    <section className={styles.section}>
        <div className={styles.sectionTitle}>{title}</div>
        {children}
    </section>
);

const Field = ({ label, children }: { label: string; children: React.ReactNode }) => (
    <label className={styles.field}>
        <span className={styles.label}>{label}</span>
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
    // Transient: cleared as soon as it is applied so a pasted password never lingers in state.
    const [connectionUrl, setConnectionUrl] = useState('');
    const [urlNotice, setUrlNotice] = useState<{ error: boolean; text: string } | null>(null);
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

    const applyConnectionUrl = () => {
        const parsed = parseConnectionUrl(connectionUrl);
        if ('error' in parsed) {
            setUrlNotice({ error: true, text: parsed.error });
            return;
        }
        if (parsed.dbType !== dbType) changeDatabaseType(parsed.dbType);
        setHost(parsed.host);
        setPort(parsed.port);
        if (parsed.database) setDatabaseName(parsed.database);
        if (parsed.dbType === 'postgres' && supabaseEndpoint(parsed.host, parsed.port)) {
            setCloudPresetId('supabase:postgres');
            setCloudProvider('supabase');
            setSslMode('verify-full');
        }
        setConnectionUrl('');
        const notes = ['Host, port, and database filled in.'];
        if (parsed.username) notes.push(`Use username “${parsed.username}” in the vault credential you select below.`);
        if (parsed.hadPassword) notes.push('The password in the string was not saved; keep it in a vault credential.');
        setUrlNotice({ error: false, text: notes.join(' ') });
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
            const confirmed = await typedConfirmDialog({
                title: 'Save a writable production profile?',
                message: 'This profile permits writes to a production database.',
                expected: name.trim(),
                confirmLabel: 'Save profile',
                danger: true,
            });
            if (!confirmed) {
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
    const supabase = dbType === 'postgres' ? supabaseEndpoint(host, port) : null;

    return (
        <div className={styles.window}>
            <header className={styles.header}>
                <h2 className={styles.title}>{connectionId ? 'Edit Connection' : 'New Secure Connection'}</h2>
                <div className={styles.subtitle}>
                    Secrets stay in the operating-system vault; connection profiles contain metadata only.
                </div>
            </header>

            <main className={styles.main}>
                <Section title="Target and safety">
                    <div className={styles.engineGrid}>
                        {(Object.keys({ mysql: 1, postgres: 1, sqlite: 1, mssql: 1, oracle: 1 }) as DbType[]).map(
                            (type) => (
                                <button
                                    key={type}
                                    type="button"
                                    onClick={() => changeDatabaseType(type)}
                                    aria-pressed={dbType === type}
                                    className={
                                        dbType === type
                                            ? `${styles.engineButton} ${styles.engineButtonActive}`
                                            : styles.engineButton
                                    }
                                >
                                    <DatabaseIcon dbType={type} size={27} />
                                    <div className={styles.engineLabel}>{getEngineDefinition(type).shortLabel}</div>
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
                    {presetHint && <div className={styles.hint}>{presetHint}</div>}
                    {engine.runtimeRequirement && (
                        <div className={styles.runtimeNote}>
                            <strong>{engine.shortLabel} runtime:</strong> {engine.runtimeRequirement}
                        </div>
                    )}
                    <div className={`${styles.row} ${styles.rowSpacedWide}`}>
                        <Field label="Connection name">
                            <input
                                className={styles.input}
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
                        className={
                            readOnly ? `${styles.readOnlyToggle} ${styles.readOnlyToggleOn}` : styles.readOnlyToggle
                        }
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
                            <small className={styles.toggleHint}>
                                Enforced in the UI boundary, backend command layer, and database session.
                            </small>
                        </span>
                    </label>
                </Section>

                <Section title="Database endpoint">
                    {dbType === 'sqlite' ? (
                        <Field label="SQLite database file">
                            <div className={styles.inline}>
                                <input
                                    className={styles.input}
                                    value={host}
                                    onChange={(event) => {
                                        setHost(event.target.value);
                                        resetStatus();
                                    }}
                                    placeholder="/path/to/database.db"
                                />
                                <button
                                    type="button"
                                    className={`${styles.button} ${styles.iconButton}`}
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
                            <Field label="Paste a connection string (optional)">
                                <div className={helperStyles.pasteRow}>
                                    <input
                                        className={styles.input}
                                        value={connectionUrl}
                                        spellCheck={false}
                                        autoComplete="off"
                                        onChange={(event) => {
                                            setConnectionUrl(event.target.value);
                                            setUrlNotice(null);
                                        }}
                                        onKeyDown={(event) => {
                                            if (event.key === 'Enter') {
                                                event.preventDefault();
                                                applyConnectionUrl();
                                            }
                                        }}
                                        placeholder="postgresql://user@host:5432/postgres"
                                    />
                                    <button
                                        type="button"
                                        className={`${styles.button} ${styles.nowrap}`}
                                        disabled={!connectionUrl.trim()}
                                        onClick={applyConnectionUrl}
                                    >
                                        Fill fields
                                    </button>
                                </div>
                            </Field>
                            {urlNotice && (
                                <div
                                    role="status"
                                    className={
                                        urlNotice.error
                                            ? `${helperStyles.notice} ${helperStyles.noticeError}`
                                            : helperStyles.notice
                                    }
                                >
                                    {urlNotice.text}
                                </div>
                            )}
                            <div className={`${styles.row} ${styles.rowSpaced}`}>
                                <Field label="Host">
                                    <input
                                        className={styles.input}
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
                                        className={styles.input}
                                        type="number"
                                        min={1}
                                        max={65535}
                                        value={port}
                                        onChange={(event) => boundedNumber(event.target.value, 1, 65535, setPort)}
                                    />
                                </Field>
                            </div>
                            <div className={styles.spacedTop}>
                                <Field
                                    label={`${engine.databaseFieldLabel}${dbType === 'oracle' ? '' : ' (optional)'}`}
                                >
                                    <input
                                        className={styles.input}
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
                            {dbType === 'postgres' && (cloudProvider === 'supabase' || supabase) && (
                                <SupabaseGuide
                                    endpoint={supabase}
                                    projectRef={supabaseProjectRef(host)}
                                    hasTlsProfile={!!tlsCertificateId}
                                    readOnly={readOnly}
                                    onManageVault={() => void openVaultWindow()}
                                />
                            )}
                            {dbType === 'postgres' && !supabase && readOnly && isTransactionPooler(host, port) && (
                                <div role="alert" className={`${helperStyles.notice} ${helperStyles.noticeError}`}>
                                    Read-only profiles cannot use a transaction-mode pooler (this looks like a Neon
                                    -pooler host). Use the direct endpoint instead.
                                </div>
                            )}
                        </>
                    )}
                </Section>

                {dbType !== 'sqlite' && (
                    <Section title="Authentication and TLS">
                        <div className={styles.row}>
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
                        <div className={`${styles.row} ${styles.rowSpaced}`}>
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
                                className={`${styles.button} ${styles.alignEnd}`}
                            >
                                Manage vault
                            </button>
                        </div>
                    </Section>
                )}

                {dbType !== 'sqlite' && (
                    <Section title="SSH tunnel">
                        <label className={styles.checkboxRow}>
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
                            <div className={styles.spacedTopWide}>
                                <div className={styles.row}>
                                    <Field label="SSH host">
                                        <input
                                            className={styles.input}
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
                                            className={styles.input}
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
                                            className={styles.input}
                                            value={sshUsername}
                                            onChange={(event) => {
                                                setSshUsername(event.target.value);
                                                resetStatus();
                                            }}
                                            placeholder="deploy"
                                        />
                                    </Field>
                                </div>
                                <div className={`${styles.row} ${styles.rowSpaced}`}>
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
                                <div className={styles.note}>
                                    Password authentication is disabled. Encrypted key passphrases are fetched by a
                                    one-shot askpass helper directly from the OS vault.
                                </div>
                            </div>
                        )}
                    </Section>
                )}

                <Section title="Query and connection budgets">
                    <div className={styles.budgetGrid}>
                        <Field label="Connect (seconds)">
                            <input
                                className={styles.input}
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
                                className={styles.input}
                                type="number"
                                min={1}
                                max={3600}
                                value={queryTimeoutSeconds}
                                onChange={(event) => boundedNumber(event.target.value, 1, 3600, setQueryTimeoutSeconds)}
                            />
                        </Field>
                        <Field label="Maximum result rows">
                            <input
                                className={styles.input}
                                type="number"
                                min={100}
                                max={100000}
                                value={queryRowLimit}
                                onChange={(event) => boundedNumber(event.target.value, 100, 100000, setQueryRowLimit)}
                            />
                        </Field>
                        <Field label="Maximum result (MiB)">
                            <input
                                className={styles.input}
                                type="number"
                                min={1}
                                max={100}
                                value={queryResultLimitMb}
                                onChange={(event) => boundedNumber(event.target.value, 1, 100, setQueryResultLimitMb)}
                            />
                        </Field>
                        <Field label="Idle pool (seconds)">
                            <input
                                className={styles.input}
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
                                className={styles.input}
                                type="number"
                                min={3}
                                max={120}
                                value={sshTimeoutSeconds}
                                onChange={(event) => boundedNumber(event.target.value, 3, 120, setSshTimeoutSeconds)}
                            />
                        </Field>
                    </div>
                    <div className={styles.note}>
                        Budgets apply independently to every raw query. A one-time relaxed run still has a hard
                        15-minute, 100,000-row, and 100 MiB safety ceiling.
                    </div>
                </Section>

                {diagnostics.length > 0 && (
                    <Section title="Connection diagnostics">
                        <div className={styles.diagnosticList}>
                            {diagnostics.map((stage) => (
                                <div key={stage.stage} className={styles.diagnosticRow}>
                                    <span
                                        className={
                                            stage.status === 'passed'
                                                ? styles.statusPassed
                                                : stage.status === 'failed'
                                                  ? styles.statusFailed
                                                  : styles.statusWarning
                                        }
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
                                    <span className={styles.diagnosticMessage}>
                                        {stage.message}
                                        {stage.recovery && (
                                            <span className={styles.diagnosticRecovery}>{stage.recovery}</span>
                                        )}
                                    </span>
                                    <span className={styles.diagnosticDuration}>
                                        {stage.duration_ms ? `${stage.duration_ms} ms` : ''}
                                    </span>
                                </div>
                            ))}
                        </div>
                    </Section>
                )}
            </main>

            <footer className={styles.footer}>
                <button
                    type="button"
                    onClick={handleTestConnection}
                    className={[
                        styles.button,
                        styles.testButton,
                        isTesting
                            ? styles.testRunning
                            : testSuccess
                              ? styles.testPassed
                              : testSuccess === false
                                ? styles.testFailed
                                : '',
                    ].join(' ')}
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
                <div className={styles.spacer} />
                <button type="button" onClick={() => void getCurrentWindow().close()} className={styles.button}>
                    Cancel
                </button>
                <button
                    type="button"
                    onClick={handleSave}
                    disabled={isSaving}
                    className={`${styles.button} ${styles.saveButton}`}
                >
                    <CiFloppyDisk size={18} /> {isSaving ? 'Saving…' : 'Save'}
                </button>
            </footer>
        </div>
    );
};
