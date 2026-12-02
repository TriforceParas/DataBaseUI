import { describe, expect, it } from 'vitest';
import { referencedTables } from './completion';
import { splitStatements, statementAt } from './statements';

describe('splitStatements', () => {
    it('ignores semicolons inside strings, identifiers, comments and dollar quotes', () => {
        const sql = [
            'SELECT \'a;b\', "we;ird" FROM t; -- trailing; comment',
            '/* block; */ UPDATE t SET x = 1;',
            'CREATE FUNCTION f() RETURNS int AS $$ BEGIN RETURN 1; END; $$ LANGUAGE plpgsql;',
            "SELECT 'it''s; fine'",
        ].join('\n');
        expect(splitStatements(sql).map((s) => s.text)).toEqual([
            'SELECT \'a;b\', "we;ird" FROM t',
            '-- trailing; comment\n/* block; */ UPDATE t SET x = 1',
            'CREATE FUNCTION f() RETURNS int AS $$ BEGIN RETURN 1; END; $$ LANGUAGE plpgsql',
            "SELECT 'it''s; fine'",
        ]);
    });

    it('drops empty and comment-only segments and reports offsets', () => {
        const sql = '  select 1;;\n-- only a comment\n;select 2';
        const statements = splitStatements(sql);
        expect(statements.map((s) => s.text)).toEqual(['select 1', 'select 2']);
        expect(sql.slice(statements[0].start, statements[0].end)).toBe('select 1');
        expect(sql.slice(statements[1].start, statements[1].end)).toBe('select 2');
    });

    it('finds the statement under the cursor, preferring the previous one in gaps', () => {
        const sql = 'select 1;\n\nselect 2;';
        const statements = splitStatements(sql);
        expect(statementAt(statements, 3)?.text).toBe('select 1');
        expect(statementAt(statements, 10)?.text).toBe('select 1');
        expect(statementAt(statements, sql.indexOf('select 2') + 2)?.text).toBe('select 2');
    });
});

describe('referencedTables', () => {
    it('maps table names and aliases used in a statement', () => {
        const refs = referencedTables(
            'SELECT c.name, o.total FROM public.customers c JOIN "orders" AS o ON o.customer_id = c.id WHERE 1=1',
            ['customers', 'orders', 'products']
        );
        expect(Object.fromEntries(refs)).toEqual({
            customers: 'customers',
            c: 'customers',
            orders: 'orders',
            o: 'orders',
        });
    });

    it('does not treat SQL keywords as aliases', () => {
        const refs = referencedTables('SELECT * FROM customers WHERE id = 1', ['customers']);
        expect([...refs.keys()]).toEqual(['customers']);
    });
});
