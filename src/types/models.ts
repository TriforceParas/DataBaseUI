/**
 * Database Model Types
 *
 * Core domain models for connections, credentials, tags, and schema.
 */

export type DbType = 'mysql' | 'postgres' | 'sqlite' | 'mssql' | 'oracle';
export type ConnectionEnvironment = 'development' | 'test' | 'staging' | 'production';
export type SshAuthMethod = 'key' | 'agent';

export interface Connection {
    id: number;
    name: string;
    db_type: DbType;
    host: string;
    port: number;
    database_name?: string;
    credential_id?: string;
    ssl_mode?: string;
    tls_certificate_id?: string;
    ssh_enabled?: boolean;
    ssh_host?: string;
    ssh_port?: number;
    ssh_username?: string;
    ssh_key_id?: string;
    ssh_host_key_policy?: 'strict' | 'accept-new';
    ssh_auth_method: SshAuthMethod;
    environment: ConnectionEnvironment;
    read_only: boolean;
    connect_timeout_seconds: number;
    query_timeout_seconds: number;
    query_row_limit: number;
    query_result_limit_bytes: number;
    idle_timeout_seconds: number;
    ssh_timeout_seconds: number;
    cloud_provider?: string;
    /** UTC `YYYY-MM-DD HH:MM:SS` of the last opened session; null until first opened. */
    last_opened_at?: string | null;
}

export interface Credential {
    id: string;
    name: string;
    username: string;
}

export interface SshKey {
    id: string;
    name: string;
    public_key_fingerprint?: string;
    is_encrypted: boolean;
    created_at: string;
}

export interface TlsCertificate {
    id: string;
    name: string;
    has_ca_certificate: boolean;
    has_client_certificate: boolean;
    has_client_key: boolean;
    created_at: string;
}

export interface DiagnosticStage {
    stage: string;
    status: 'passed' | 'failed' | 'warning' | 'pending' | 'cancelled';
    message: string;
    recovery: string;
    duration_ms: number;
}

export interface SessionHealth {
    healthy: boolean;
    latency_ms?: number;
    read_only: boolean;
    environment: ConnectionEnvironment;
    message: string;
}

export interface Tag {
    id: number;
    name: string;
    color: string;
}

export interface TableTag {
    tag_id: number;
    table_name: string;
    connection_id: number;
    database_name: string;
    order_index?: number;
}

export interface SavedQuery {
    id: number;
    name: string;
    query: string;
    connection_id: number;
}

export interface ForeignKey {
    referenced_table: string;
    referenced_column: string;
}

export interface ColumnSchema {
    name: string;
    type_name: string;
    is_nullable: boolean;
    is_primary_key: boolean;
    is_auto_increment: boolean;
    is_unique: boolean;
    default_value: string | null;
    foreign_key?: ForeignKey;
}
