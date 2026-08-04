import { invokeCommand } from './client';
import { type Credential, type SshKey, type TlsCertificate } from '../types';

export const listCredentials = () => invokeCommand<Credential[]>('list_credentials');

export const saveCredential = (name: string, username: string, password: string) =>
    invokeCommand<string>('save_credential', { name, username, password });

export const deleteCredential = (id: string) => invokeCommand<void>('delete_credential', { id });

export const listSshKeys = () => invokeCommand<SshKey[]>('list_ssh_keys');

export const saveSshKey = (name: string, privateKey: string, passphrase?: string) =>
    invokeCommand<string>('save_ssh_key', { name, privateKey, passphrase: passphrase || null });

export const deleteSshKey = (id: string) => invokeCommand<void>('delete_ssh_key', { id });

export const listTlsCertificates = () => invokeCommand<TlsCertificate[]>('list_tls_certificates');

export const saveTlsCertificate = (
    name: string,
    caCertificate?: string,
    clientCertificate?: string,
    clientKey?: string
) =>
    invokeCommand<string>('save_tls_certificate', {
        name,
        caCertificate: caCertificate || null,
        clientCertificate: clientCertificate || null,
        clientKey: clientKey || null,
    });

export const deleteTlsCertificate = (id: string) => invokeCommand<void>('delete_tls_certificate', { id });
