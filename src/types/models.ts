/**
 * Database Model Types
 * 
 * Core domain models for connections, credentials, tags, and schema.
 */

export type DbType = 'mysql' | 'postgres' | 'sqlite';

export interface Connection {
    id: number;
    name: string;
    db_type: DbType;
    host: string;
    port: number;
    database_name?: string;
    credential_id?: string;
    ssl_mode?: string;
    ssh_enabled?: boolean;
    ssh_host?: string;
    ssh_port?: number;
    ssh_username?: string;
    ssh_key_id?: string;
    ssh_host_key_policy?: 'strict' | 'accept-new';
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
    created_at: string;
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

export interface SavedFunction {
    id: number;
    name: string;
    function_body: string;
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
