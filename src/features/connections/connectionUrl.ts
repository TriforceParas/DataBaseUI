import type { DbType } from '../../types';

/**
 * Connection-string parsing and cloud endpoint rules for the connection editor.
 * The Supabase / Neon rules mirror `src-tauri/src/services/cloud_postgres.rs`.
 */

export type SupabaseEndpoint = 'direct' | 'session-pooler' | 'transaction-pooler';

const normalized = (host: string) => host.trim().replace(/\.$/, '').toLowerCase();

export const supabaseEndpoint = (host: string, port: number): SupabaseEndpoint | null => {
    const h = normalized(host);
    if (h.endsWith('.pooler.supabase.com')) return port === 6543 ? 'transaction-pooler' : 'session-pooler';
    if (h.startsWith('db.') && h.endsWith('.supabase.co')) return 'direct';
    return null;
};

/** Project ref from a direct host (`db.<ref>.supabase.co`); pooler hosts don't carry it. */
export const supabaseProjectRef = (host: string): string | null => {
    const match = /^db\.([a-z0-9]+)\.supabase\.co$/.exec(normalized(host));
    return match ? match[1] : null;
};

export const isTransactionPooler = (host: string, port: number): boolean => {
    const h = normalized(host);
    if (supabaseEndpoint(h, port) === 'transaction-pooler') return true;
    return h.endsWith('.neon.tech') && h.split('.')[0].endsWith('-pooler');
};

export interface ParsedConnectionUrl {
    dbType: DbType;
    host: string;
    port: number;
    database: string | null;
    username: string | null;
    /** The string contained a password. It is never returned; it belongs in a vault credential. */
    hadPassword: boolean;
}

const SCHEMES: Record<string, { dbType: DbType; port: number }> = {
    postgres: { dbType: 'postgres', port: 5432 },
    postgresql: { dbType: 'postgres', port: 5432 },
    mysql: { dbType: 'mysql', port: 3306 },
    mariadb: { dbType: 'mysql', port: 3306 },
    sqlserver: { dbType: 'mssql', port: 1433 },
    mssql: { dbType: 'mssql', port: 1433 },
    oracle: { dbType: 'oracle', port: 1521 },
};

export const parseConnectionUrl = (input: string): ParsedConnectionUrl | { error: string } => {
    const raw = input.trim();
    const schemeMatch = /^([a-z][a-z0-9+.-]*):\/\//i.exec(raw);
    if (!schemeMatch) return { error: 'Expected a URL such as postgresql://user@host:5432/database.' };

    const scheme = schemeMatch[1].toLowerCase().split('+')[0];
    const engine = SCHEMES[scheme];
    if (!engine) return { error: `Unsupported connection string scheme “${schemeMatch[1]}”.` };

    let url: URL;
    try {
        // Parse with a neutral scheme so the WHATWG parser treats it as a hierarchical URL.
        url = new URL(`http://${raw.slice(schemeMatch[0].length)}`);
    } catch {
        return { error: 'The connection string could not be parsed.' };
    }

    const host = url.hostname.replace(/^\[|\]$/g, '');
    if (!host) return { error: 'The connection string has no host.' };

    const port = url.port ? Number(url.port) : engine.port;
    if (!Number.isInteger(port) || port < 1 || port > 65535) return { error: 'The port is not valid.' };

    const decode = (value: string) => {
        try {
            return decodeURIComponent(value);
        } catch {
            return value;
        }
    };
    const path = decode(url.pathname.replace(/^\/+/, '').split('/')[0] ?? '');
    const database = path || url.searchParams.get('database') || url.searchParams.get('dbname') || null;

    return {
        dbType: engine.dbType,
        host,
        port,
        database,
        username: url.username ? decode(url.username) : null,
        hadPassword: url.password !== '',
    };
};
