import { type DbType } from '../../types';

/** Tables referenced by a statement, keyed by the name or alias used to qualify columns. */
export function referencedTables(sql: string, knownTables: string[]): Map<string, string> {
    const known = new Map(knownTables.map((table) => [table.toLowerCase(), table]));
    const refs = new Map<string, string>();
    const clause =
        /\b(?:from|join|update|into|table)\s+((?:[`"[]?[\w$]+[`"\]]?\.)?[`"[]?([\w$]+)[`"\]]?)(?:\s+(?:as\s+)?([A-Za-z_][\w$]*))?/gi;
    const notAlias = new Set([
        'where',
        'join',
        'left',
        'right',
        'inner',
        'outer',
        'full',
        'cross',
        'on',
        'using',
        'group',
        'order',
        'limit',
        'set',
        'values',
        'select',
        'having',
        'union',
        'natural',
        'offset',
        'returning',
    ]);

    for (const match of sql.matchAll(clause)) {
        const table = known.get(match[2].toLowerCase());
        if (!table) continue;
        refs.set(table.toLowerCase(), table);
        const alias = match[3];
        if (alias && !notAlias.has(alias.toLowerCase())) refs.set(alias.toLowerCase(), table);
    }
    return refs;
}

export const SQL_KEYWORDS = [
    'SELECT',
    'FROM',
    'WHERE',
    'AND',
    'OR',
    'NOT',
    'IN',
    'IS',
    'NULL',
    'LIKE',
    'ILIKE',
    'BETWEEN',
    'EXISTS',
    'AS',
    'DISTINCT',
    'JOIN',
    'INNER JOIN',
    'LEFT JOIN',
    'RIGHT JOIN',
    'FULL OUTER JOIN',
    'CROSS JOIN',
    'ON',
    'USING',
    'GROUP BY',
    'ORDER BY',
    'HAVING',
    'LIMIT',
    'OFFSET',
    'ASC',
    'DESC',
    'UNION',
    'UNION ALL',
    'INTERSECT',
    'EXCEPT',
    'CASE',
    'WHEN',
    'THEN',
    'ELSE',
    'END',
    'INSERT INTO',
    'VALUES',
    'UPDATE',
    'SET',
    'DELETE FROM',
    'RETURNING',
    'WITH',
    'CREATE TABLE',
    'CREATE INDEX',
    'CREATE VIEW',
    'ALTER TABLE',
    'ADD COLUMN',
    'DROP TABLE',
    'DROP COLUMN',
    'TRUNCATE',
    'PRIMARY KEY',
    'FOREIGN KEY',
    'REFERENCES',
    'DEFAULT',
    'UNIQUE',
    'CHECK',
    'CONSTRAINT',
    'BEGIN',
    'COMMIT',
    'ROLLBACK',
    'EXPLAIN',
    'OVER',
    'PARTITION BY',
    'WINDOW',
];

const SQL_FUNCTIONS = [
    'COUNT',
    'SUM',
    'AVG',
    'MIN',
    'MAX',
    'COALESCE',
    'NULLIF',
    'CAST',
    'LOWER',
    'UPPER',
    'TRIM',
    'LENGTH',
    'SUBSTRING',
    'REPLACE',
    'CONCAT',
    'ROUND',
    'ABS',
    'NOW',
    'CURRENT_DATE',
    'CURRENT_TIMESTAMP',
    'ROW_NUMBER',
    'RANK',
    'DENSE_RANK',
    'LAG',
    'LEAD',
];

const DIALECT_FUNCTIONS: Partial<Record<DbType, string[]>> = {
    postgres: ['STRING_AGG', 'ARRAY_AGG', 'JSONB_BUILD_OBJECT', 'TO_CHAR', 'DATE_TRUNC', 'GEN_RANDOM_UUID', 'EXTRACT'],
    mysql: ['GROUP_CONCAT', 'IFNULL', 'DATE_FORMAT', 'JSON_EXTRACT', 'UUID', 'DATE_ADD'],
    sqlite: ['IFNULL', 'GROUP_CONCAT', 'STRFTIME', 'JSON_EXTRACT', 'DATETIME'],
    mssql: ['ISNULL', 'GETDATE', 'DATEADD', 'DATEDIFF', 'NEWID', 'STRING_AGG', 'TOP'],
    oracle: ['NVL', 'SYSDATE', 'TO_DATE', 'TO_CHAR', 'LISTAGG', 'ROWNUM'],
};

export const functionsFor = (dbType: DbType) => [...SQL_FUNCTIONS, ...(DIALECT_FUNCTIONS[dbType] ?? [])];

/** `sql-formatter` language id for each engine. */
export const FORMATTER_LANGUAGE: Record<DbType, string> = {
    postgres: 'postgresql',
    mysql: 'mysql',
    sqlite: 'sqlite',
    mssql: 'transactsql',
    oracle: 'plsql',
};

export const DIALECT_LABEL: Record<DbType, string> = {
    postgres: 'PostgreSQL',
    mysql: 'MySQL',
    sqlite: 'SQLite',
    mssql: 'T-SQL',
    oracle: 'PL/SQL',
};
