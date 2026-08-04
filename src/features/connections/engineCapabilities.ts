import { type DbType } from '../../types';

export type EngineCapability =
    | 'browse'
    | 'query'
    | 'gridRead'
    | 'gridWrite'
    | 'schemaRead'
    | 'schemaWrite'
    | 'databaseManagement'
    | 'tlsCertificates'
    | 'sshTunnel'
    | 'queryCancellation'
    | 'explainPlan'
    | 'operations';

export interface EngineDefinition {
    id: DbType;
    label: string;
    shortLabel: string;
    defaultPort: number;
    databaseFieldLabel: string;
    databasePlaceholder: string;
    tlsModes: ReadonlyArray<{ value: string; label: string }>;
    capabilities: Readonly<Record<EngineCapability, boolean>>;
    runtimeRequirement?: string;
}

const fullSqlCapabilities: Record<EngineCapability, boolean> = {
    browse: true,
    query: true,
    gridRead: true,
    gridWrite: true,
    schemaRead: true,
    schemaWrite: true,
    databaseManagement: true,
    tlsCertificates: true,
    sshTunnel: true,
    queryCancellation: false,
    explainPlan: false,
    operations: false,
};

export const ENGINE_DEFINITIONS: Readonly<Record<DbType, EngineDefinition>> = {
    mysql: {
        id: 'mysql',
        label: 'MySQL',
        shortLabel: 'MySQL',
        defaultPort: 3306,
        databaseFieldLabel: 'Database',
        databasePlaceholder: 'application_db',
        tlsModes: [
            { value: 'disabled', label: 'Disabled' },
            { value: 'preferred', label: 'Prefer encrypted' },
            { value: 'required', label: 'Require encryption' },
            { value: 'verify_ca', label: 'Verify certificate authority' },
            { value: 'verify_identity', label: 'Verify CA + hostname' },
        ],
        capabilities: fullSqlCapabilities,
    },
    postgres: {
        id: 'postgres',
        label: 'PostgreSQL',
        shortLabel: 'Postgres',
        defaultPort: 5432,
        databaseFieldLabel: 'Database',
        databasePlaceholder: 'postgres',
        tlsModes: [
            { value: 'disable', label: 'Disabled' },
            { value: 'prefer', label: 'Prefer encrypted' },
            { value: 'require', label: 'Require encryption' },
            { value: 'verify-ca', label: 'Verify certificate authority' },
            { value: 'verify-full', label: 'Verify CA + hostname' },
        ],
        capabilities: fullSqlCapabilities,
    },
    sqlite: {
        id: 'sqlite',
        label: 'SQLite',
        shortLabel: 'SQLite',
        defaultPort: 0,
        databaseFieldLabel: 'Database file',
        databasePlaceholder: '/path/to/database.sqlite',
        tlsModes: [],
        capabilities: {
            ...fullSqlCapabilities,
            databaseManagement: false,
            tlsCertificates: false,
            sshTunnel: false,
        },
    },
    mssql: {
        id: 'mssql',
        label: 'Microsoft SQL Server',
        shortLabel: 'SQL Server',
        defaultPort: 1433,
        databaseFieldLabel: 'Database',
        databasePlaceholder: 'master',
        tlsModes: [
            { value: 'required', label: 'Require encryption and verify certificate' },
            { value: 'trust-server-certificate', label: 'Encrypt and trust server certificate' },
        ],
        capabilities: {
            ...fullSqlCapabilities,
            gridWrite: false,
            schemaWrite: false,
            databaseManagement: false,
            tlsCertificates: false,
        },
    },
    oracle: {
        id: 'oracle',
        label: 'Oracle Database',
        shortLabel: 'Oracle',
        defaultPort: 1521,
        databaseFieldLabel: 'Service name',
        databasePlaceholder: 'FREEPDB1',
        tlsModes: [
            { value: 'required', label: 'Oracle Net encryption / TCPS' },
            { value: 'disabled', label: 'Unencrypted TCP' },
        ],
        capabilities: {
            ...fullSqlCapabilities,
            gridWrite: false,
            schemaWrite: false,
            databaseManagement: false,
            tlsCertificates: false,
        },
        runtimeRequirement: 'Oracle Instant Client 11.2 or newer must be installed and discoverable.',
    },
};

export const getEngineDefinition = (dbType: DbType): EngineDefinition => ENGINE_DEFINITIONS[dbType];

export const supportsEngineCapability = (dbType: DbType, capability: EngineCapability): boolean =>
    ENGINE_DEFINITIONS[dbType].capabilities[capability];
