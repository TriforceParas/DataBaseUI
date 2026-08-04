import { invokeCommand } from './client';
import {
    type Connection,
    type ConnectionEnvironment,
    type DbType,
    type DiagnosticStage,
    type SessionHealth,
    type SshAuthMethod,
} from '../types';

export interface ConnectionConfigInput {
    dbType: DbType;
    host: string;
    port: number;
    databaseName: string | null;
    credentialId: string | null;
    sslMode: string | null;
    tlsCertificateId: string | null;
    sshEnabled: boolean;
    sshHost: string | null;
    sshPort: number | null;
    sshUsername: string | null;
    sshKeyId: string | null;
    sshHostKeyPolicy: 'strict' | 'accept-new' | null;
    sshAuthMethod: SshAuthMethod;
    environment: ConnectionEnvironment;
    readOnly: boolean;
    connectTimeoutSeconds: number;
    queryTimeoutSeconds: number;
    queryRowLimit: number;
    queryResultLimitBytes: number;
    idleTimeoutSeconds: number;
    sshTimeoutSeconds: number;
    cloudProvider: string | null;
}

export const listConnections = () => invokeCommand<Connection[]>('list_connections');

export interface ConnectionProfileImportResult {
    imported: number;
    relinked_credentials: number;
    relinked_tls_profiles: number;
    relinked_ssh_keys: number;
    needs_secret_relink: number;
}

export const exportConnectionProfiles = (connectionIds?: number[]) =>
    invokeCommand<string>('export_connection_profiles', { connectionIds: connectionIds ?? null });

export const importConnectionProfiles = (content: string, relinkVaultItems: boolean) =>
    invokeCommand<ConnectionProfileImportResult>('import_connection_profiles', { content, relinkVaultItems });

export const saveConnectionProfile = (name: string, config: ConnectionConfigInput) =>
    invokeCommand<number>('save_connection', { name, ...config });

export const updateConnectionProfile = (id: number, name: string, config: ConnectionConfigInput) =>
    invokeCommand<void>('update_connection', { id, name, ...config });

export const deleteConnection = (id: number) => invokeCommand<void>('delete_connection', { id });

export const verifyConnectionConfig = (config: ConnectionConfigInput) =>
    invokeCommand<void>('verify_connection_config', config);

export const diagnoseConnectionConfig = (diagnosticId: string, config: ConnectionConfigInput) =>
    invokeCommand<DiagnosticStage[]>('diagnose_connection_config', { diagnosticId, ...config });

export const cancelConnectionDiagnostics = (diagnosticId: string) =>
    invokeCommand<void>('cancel_connection_diagnostics', { diagnosticId });

export const verifyConnectionById = (connectionId: number) =>
    invokeCommand<void>('verify_connection_by_id', { connectionId });

export const verifyConnectionManual = (connectionId: number, username: string, password: string) =>
    invokeCommand<void>('verify_connection_manual', { connectionId, username, password });

export const getConnectionString = (connectionId: number, databaseName?: string) =>
    invokeCommand<string>('get_connection_string', { connectionId, databaseName });

export const createSession = (connectionId: number, databaseName?: string) =>
    invokeCommand<string>('create_session', { connectionId, databaseName });

export const closeSession = (sessionId: string) => invokeCommand<void>('close_session', { sessionId });

export const checkSessionHealth = (sessionId: string) =>
    invokeCommand<SessionHealth>('check_session_health', { sessionId });
