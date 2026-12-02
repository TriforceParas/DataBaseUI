/**
 * Lexer-aware SQL statement splitting. Semicolons inside string literals, quoted identifiers,
 * comments and Postgres dollar-quoted bodies do not end a statement.
 */

export interface SqlStatement {
    /** Statement text without the terminating semicolon, trimmed. */
    text: string;
    /** Offset of the first non-whitespace character. */
    start: number;
    /** Offset just past the last character of the statement (before any `;`). */
    end: number;
}

const isBlank = (text: string) => /^\s*$/.test(text.replace(/--[^\n]*|\/\*[\s\S]*?\*\//g, ''));

export function splitStatements(sql: string): SqlStatement[] {
    const statements: SqlStatement[] = [];
    let segmentStart = 0;
    let i = 0;

    const push = (end: number) => {
        const raw = sql.slice(segmentStart, end);
        if (!isBlank(raw)) {
            const leading = raw.length - raw.trimStart().length;
            const trailing = raw.length - raw.trimEnd().length;
            statements.push({
                text: raw.trim(),
                start: segmentStart + leading,
                end: end - trailing,
            });
        }
    };

    while (i < sql.length) {
        const ch = sql[i];
        const next = sql[i + 1];

        if (ch === '-' && next === '-') {
            const newline = sql.indexOf('\n', i);
            i = newline === -1 ? sql.length : newline + 1;
        } else if (ch === '/' && next === '*') {
            const close = sql.indexOf('*/', i + 2);
            i = close === -1 ? sql.length : close + 2;
        } else if (ch === "'" || ch === '"' || ch === '`') {
            // Quotes are escaped by doubling ('it''s'); MySQL also allows backslash escapes in strings.
            i++;
            while (i < sql.length) {
                if (sql[i] === '\\' && ch !== '`') {
                    i += 2;
                } else if (sql[i] === ch && sql[i + 1] === ch) {
                    i += 2;
                } else if (sql[i] === ch) {
                    i++;
                    break;
                } else {
                    i++;
                }
            }
        } else if (ch === '[') {
            // SQL Server bracketed identifier.
            const close = sql.indexOf(']', i + 1);
            i = close === -1 ? sql.length : close + 1;
        } else if (ch === '$') {
            // Postgres dollar quoting: $$ ... $$ or $tag$ ... $tag$.
            const tag = /^\$[A-Za-z_]*\$/.exec(sql.slice(i))?.[0];
            if (tag) {
                const close = sql.indexOf(tag, i + tag.length);
                i = close === -1 ? sql.length : close + tag.length;
            } else {
                i++;
            }
        } else if (ch === ';') {
            push(i);
            i++;
            segmentStart = i;
        } else {
            i++;
        }
    }
    push(sql.length);
    return statements;
}

/**
 * The statement containing `offset`. A cursor sitting on blank lines or just after a `;`
 * belongs to the nearest preceding statement, which matches what users expect from Ctrl+Enter.
 */
export function statementAt(statements: SqlStatement[], offset: number): SqlStatement | null {
    let candidate: SqlStatement | null = null;
    for (const statement of statements) {
        if (statement.start > offset) break;
        candidate = statement;
    }
    return candidate ?? statements[0] ?? null;
}
