import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { confirmDialog } from '../common/dialogService';
import { emit } from '@tauri-apps/api/event';
import { RiAddLine, RiDeleteBin7Line, RiKey2Line, RiSearchLine, RiShieldKeyholeLine } from 'react-icons/ri';
import { type Credential, type SshKey, type TlsCertificate } from '../../types';
import * as api from '../../api';

type AddMode = 'credential' | 'ssh' | 'tls' | null;

const fieldStyle: React.CSSProperties = {
    width: '100%',
    boxSizing: 'border-box',
    padding: '0.68rem',
    borderRadius: 5,
    border: '1px solid #4a5568',
    background: '#171923',
    color: '#fff',
};

const SecretField = ({
    label,
    value,
    onChange,
    multiline = false,
    placeholder,
}: {
    label: string;
    value: string;
    onChange: (value: string) => void;
    multiline?: boolean;
    placeholder?: string;
}) => (
    <label style={{ display: 'block' }}>
        <span style={{ display: 'block', marginBottom: 5, color: '#cbd5e0', fontSize: '0.8rem', fontWeight: 600 }}>
            {label}
        </span>
        {multiline ? (
            <textarea
                style={{
                    ...fieldStyle,
                    minHeight: 105,
                    resize: 'vertical',
                    fontFamily: 'monospace',
                    fontSize: '0.76rem',
                }}
                value={value}
                onChange={(event) => onChange(event.target.value)}
                placeholder={placeholder}
                spellCheck={false}
            />
        ) : (
            <input
                style={fieldStyle}
                type={
                    label.toLowerCase().includes('password') || label.toLowerCase().includes('passphrase')
                        ? 'password'
                        : 'text'
                }
                value={value}
                onChange={(event) => onChange(event.target.value)}
                placeholder={placeholder}
                autoComplete="off"
            />
        )}
    </label>
);

export const VaultWindow: React.FC = () => {
    const [credentials, setCredentials] = useState<Credential[]>([]);
    const [sshKeys, setSshKeys] = useState<SshKey[]>([]);
    const [tlsProfiles, setTlsProfiles] = useState<TlsCertificate[]>([]);
    const [mode, setMode] = useState<AddMode>(null);
    const [search, setSearch] = useState('');
    const [error, setError] = useState<string | null>(null);

    const [name, setName] = useState('');
    const [username, setUsername] = useState('');
    const [password, setPassword] = useState('');
    const [privateKey, setPrivateKey] = useState('');
    const [passphrase, setPassphrase] = useState('');
    const [caCertificate, setCaCertificate] = useState('');
    const [clientCertificate, setClientCertificate] = useState('');
    const [clientKey, setClientKey] = useState('');

    const refresh = useCallback(async () => {
        const [credentialItems, sshItems, tlsItems] = await Promise.all([
            api.listCredentials(),
            api.listSshKeys(),
            api.listTlsCertificates(),
        ]);
        setCredentials(credentialItems);
        setSshKeys(sshItems);
        setTlsProfiles(tlsItems);
    }, []);

    useEffect(() => {
        void refresh().catch((error) => setError(String(error)));
    }, [refresh]);

    const resetForm = () => {
        setMode(null);
        setName('');
        setUsername('');
        setPassword('');
        setPrivateKey('');
        setPassphrase('');
        setCaCertificate('');
        setClientCertificate('');
        setClientKey('');
        setError(null);
    };

    const finishMutation = async () => {
        resetForm();
        await refresh();
        await emit('vault-changed');
    };

    const saveCredential = async () => {
        if (!name.trim() || !username.trim() || !password)
            return setError('Name, username, and password are required.');
        setError(null);
        try {
            await api.saveCredential(name.trim(), username, password);
            await finishMutation();
        } catch (reason) {
            setError(String(reason));
        }
    };

    const saveSshKey = async () => {
        if (!name.trim() || !privateKey.includes('PRIVATE KEY'))
            return setError('A name and PEM/OpenSSH private key are required.');
        setError(null);
        try {
            await api.saveSshKey(name.trim(), privateKey, passphrase);
            await finishMutation();
        } catch (reason) {
            setError(String(reason));
        }
    };

    const saveTlsProfile = async () => {
        if (!name.trim()) return setError('A TLS profile name is required.');
        if (!caCertificate.trim() && (!clientCertificate.trim() || !clientKey.trim()))
            return setError('Add a CA bundle, a client certificate/key pair, or both.');
        setError(null);
        try {
            await api.saveTlsCertificate(name.trim(), caCertificate, clientCertificate, clientKey);
            await finishMutation();
        } catch (reason) {
            setError(String(reason));
        }
    };

    const remove = async (kind: 'credential' | 'ssh' | 'tls', id: string, itemName: string) => {
        const label = kind === 'tls' ? 'TLS profile' : kind === 'ssh' ? 'SSH key' : 'credential';
        const confirmed = await confirmDialog({
            title: `Delete ${label}?`,
            message: `“${itemName}” will be removed from the OS vault. Connections that use it will need a new ${label}.`,
            confirmLabel: 'Delete',
            danger: true,
        });
        if (!confirmed) return;
        try {
            if (kind === 'credential') await api.deleteCredential(id);
            else if (kind === 'ssh') await api.deleteSshKey(id);
            else await api.deleteTlsCertificate(id);
            await refresh();
            await emit('vault-changed');
        } catch (reason) {
            setError(String(reason));
        }
    };

    const normalizedSearch = search.trim().toLowerCase();
    const visibleCredentials = useMemo(
        () =>
            credentials.filter(
                (item) => !normalizedSearch || `${item.name} ${item.username}`.toLowerCase().includes(normalizedSearch)
            ),
        [credentials, normalizedSearch]
    );
    const visibleSshKeys = useMemo(
        () => sshKeys.filter((item) => !normalizedSearch || item.name.toLowerCase().includes(normalizedSearch)),
        [sshKeys, normalizedSearch]
    );
    const visibleTlsProfiles = useMemo(
        () => tlsProfiles.filter((item) => !normalizedSearch || item.name.toLowerCase().includes(normalizedSearch)),
        [tlsProfiles, normalizedSearch]
    );

    const card = (kind: 'credential' | 'ssh' | 'tls', id: string, itemName: string, subtitle: string) => (
        <div
            key={`${kind}-${id}`}
            style={{
                display: 'flex',
                alignItems: 'center',
                gap: 12,
                padding: '0.85rem 1rem',
                border: '1px solid #3b4352',
                borderRadius: 8,
                background: '#252b37',
            }}
        >
            <div
                style={{
                    width: 35,
                    height: 35,
                    borderRadius: 8,
                    display: 'grid',
                    placeItems: 'center',
                    background: kind === 'tls' ? '#164e63' : kind === 'ssh' ? '#4c1d95' : '#1e40af',
                }}
            >
                <RiKey2Line />
            </div>
            <div style={{ flex: 1 }}>
                <strong>{itemName}</strong>
                <div style={{ color: '#a0aec0', fontSize: '0.76rem', marginTop: 3 }}>{subtitle}</div>
            </div>
            <button
                type="button"
                aria-label={`Delete ${itemName}`}
                onClick={() => void remove(kind, id, itemName)}
                style={{
                    border: 0,
                    background: 'rgba(239,68,68,.12)',
                    color: '#fc8181',
                    borderRadius: 6,
                    padding: 8,
                    cursor: 'pointer',
                }}
            >
                <RiDeleteBin7Line />
            </button>
        </div>
    );

    return (
        <div
            style={{
                height: '100vh',
                display: 'flex',
                flexDirection: 'column',
                background: '#171923',
                color: '#edf2f7',
                fontFamily: 'Inter, system-ui, sans-serif',
            }}
        >
            <header
                style={{
                    display: 'flex',
                    alignItems: 'center',
                    gap: 12,
                    padding: '1rem 1.4rem',
                    borderBottom: '1px solid #2d3748',
                    background: '#222834',
                }}
            >
                <div style={{ background: 'linear-gradient(135deg,#fbbf24,#d97706)', padding: 8, borderRadius: 8 }}>
                    <RiShieldKeyholeLine size={23} />
                </div>
                <div>
                    <h1 style={{ fontSize: '1.1rem', margin: 0 }}>Operating-system vault</h1>
                    <div style={{ color: '#a0aec0', fontSize: '0.73rem', marginTop: 3 }}>
                        Passwords, SSH keys, passphrases, and TLS material never enter profile storage.
                    </div>
                </div>
            </header>

            <div style={{ display: 'flex', gap: 8, padding: '1rem 1.4rem', borderBottom: '1px solid #2d3748' }}>
                <div style={{ position: 'relative', flex: 1 }}>
                    <RiSearchLine style={{ position: 'absolute', top: 10, left: 10, color: '#718096' }} />
                    <input
                        style={{ ...fieldStyle, paddingLeft: 34 }}
                        value={search}
                        onChange={(event) => setSearch(event.target.value)}
                        placeholder="Search vault metadata…"
                    />
                </div>
                {(
                    [
                        ['credential', 'Database credential'],
                        ['ssh', 'SSH key'],
                        ['tls', 'TLS profile'],
                    ] as const
                ).map(([value, label]) => (
                    <button
                        key={value}
                        type="button"
                        onClick={() => {
                            resetForm();
                            setMode(value);
                        }}
                        style={{
                            border: 0,
                            borderRadius: 6,
                            padding: '0 0.85rem',
                            background: value === 'tls' ? '#0e7490' : value === 'ssh' ? '#6b46c1' : '#2b6cb0',
                            color: '#fff',
                            cursor: 'pointer',
                            fontWeight: 650,
                            display: 'flex',
                            alignItems: 'center',
                            gap: 5,
                        }}
                    >
                        <RiAddLine /> {label}
                    </button>
                ))}
            </div>

            <main style={{ flex: 1, overflowY: 'auto', padding: '1.2rem 1.4rem' }}>
                {mode && (
                    <section
                        style={{
                            border: '1px solid #4a5568',
                            borderRadius: 9,
                            background: '#252b37',
                            padding: '1rem',
                            marginBottom: '1rem',
                        }}
                    >
                        <h2 style={{ margin: '0 0 0.9rem', fontSize: '0.95rem' }}>
                            New{' '}
                            {mode === 'credential'
                                ? 'database credential'
                                : mode === 'ssh'
                                  ? 'SSH private key'
                                  : 'TLS certificate profile'}
                        </h2>
                        <div style={{ display: 'grid', gap: 11 }}>
                            <SecretField
                                label="Friendly name"
                                value={name}
                                onChange={setName}
                                placeholder={
                                    mode === 'tls' ? 'AWS production CA + client certificate' : 'Production access'
                                }
                            />
                            {mode === 'credential' && (
                                <>
                                    <SecretField label="Username" value={username} onChange={setUsername} />
                                    <SecretField label="Password" value={password} onChange={setPassword} />
                                </>
                            )}
                            {mode === 'ssh' && (
                                <>
                                    <SecretField
                                        label="Private key"
                                        value={privateKey}
                                        onChange={setPrivateKey}
                                        multiline
                                        placeholder="-----BEGIN OPENSSH PRIVATE KEY-----"
                                    />
                                    <SecretField
                                        label="Passphrase (optional)"
                                        value={passphrase}
                                        onChange={setPassphrase}
                                    />
                                    <div style={{ color: '#a0aec0', fontSize: '0.74rem' }}>
                                        The key and passphrase use separate vault entries. The passphrase is supplied to
                                        OpenSSH through a one-shot askpass helper, never a process argument.
                                    </div>
                                </>
                            )}
                            {mode === 'tls' && (
                                <>
                                    <SecretField
                                        label="CA bundle (optional)"
                                        value={caCertificate}
                                        onChange={setCaCertificate}
                                        multiline
                                        placeholder="-----BEGIN CERTIFICATE-----"
                                    />
                                    <SecretField
                                        label="Client certificate (optional; requires key)"
                                        value={clientCertificate}
                                        onChange={setClientCertificate}
                                        multiline
                                        placeholder="-----BEGIN CERTIFICATE-----"
                                    />
                                    <SecretField
                                        label="Client private key (optional; requires certificate)"
                                        value={clientKey}
                                        onChange={setClientKey}
                                        multiline
                                        placeholder="-----BEGIN PRIVATE KEY-----"
                                    />
                                </>
                            )}
                            {error && (
                                <div role="alert" style={{ color: '#fc8181', fontSize: '0.8rem' }}>
                                    {error}
                                </div>
                            )}
                            <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                                <button
                                    type="button"
                                    onClick={resetForm}
                                    style={{ ...fieldStyle, width: 'auto', cursor: 'pointer' }}
                                >
                                    Cancel
                                </button>
                                <button
                                    type="button"
                                    onClick={() =>
                                        void (mode === 'credential'
                                            ? saveCredential()
                                            : mode === 'ssh'
                                              ? saveSshKey()
                                              : saveTlsProfile())
                                    }
                                    style={{
                                        ...fieldStyle,
                                        width: 'auto',
                                        border: 0,
                                        background: '#3182ce',
                                        cursor: 'pointer',
                                        fontWeight: 700,
                                    }}
                                >
                                    Store securely
                                </button>
                            </div>
                        </div>
                    </section>
                )}

                {!mode && error && (
                    <div role="alert" style={{ marginBottom: 10, color: '#fc8181' }}>
                        {error}
                    </div>
                )}
                <div style={{ display: 'grid', gap: 9 }}>
                    {visibleCredentials.map((item) =>
                        card('credential', item.id, item.name, `Database credential · ${item.username}`)
                    )}
                    {visibleSshKeys.map((item) =>
                        card(
                            'ssh',
                            item.id,
                            item.name,
                            `SSH private key · ${item.is_encrypted ? 'passphrase protected' : 'unencrypted'}`
                        )
                    )}
                    {visibleTlsProfiles.map((item) =>
                        card(
                            'tls',
                            item.id,
                            item.name,
                            `TLS · ${item.has_ca_certificate ? 'CA trust' : ''}${item.has_ca_certificate && item.has_client_key ? ' + ' : ''}${item.has_client_key ? 'client authentication' : ''}`
                        )
                    )}
                    {visibleCredentials.length + visibleSshKeys.length + visibleTlsProfiles.length === 0 && (
                        <div style={{ textAlign: 'center', color: '#718096', padding: '3rem' }}>
                            <RiShieldKeyholeLine size={42} style={{ opacity: 0.3 }} />
                            <div style={{ marginTop: 10 }}>No matching vault entries.</div>
                        </div>
                    )}
                </div>
            </main>
        </div>
    );
};
