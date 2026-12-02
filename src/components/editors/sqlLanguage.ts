/**
 * Monaco SQL integration shared by every query editor: app-themed colours, completions,
 * run lenses and document formatting. Providers are registered once for the `sql` language
 * and dispatch to the editor that owns the model, so multiple open query tabs neither
 * duplicate suggestions nor run each other's queries.
 */
import type * as Monaco from 'monaco-editor/esm/vs/editor/editor.api.js';
import { type DbType } from '../../types';
import { THEMES } from '../../utils/themeUtils';
import { FORMATTER_LANGUAGE, SQL_KEYWORDS, functionsFor, referencedTables } from '../../features/sql/completion';
import { splitStatements } from '../../features/sql/statements';

export interface SqlModelContext {
    dbType: DbType;
    tables: string[];
    getColumns: (table: string) => Promise<string[]>;
    runCommandId: string;
}

const contexts = new Map<string, () => SqlModelContext>();
let registered = false;

export const bindModel = (model: Monaco.editor.ITextModel, getContext: () => SqlModelContext) => {
    contexts.set(model.uri.toString(), getContext);
    return () => contexts.delete(model.uri.toString());
};

const contextFor = (model: Monaco.editor.ITextModel) => contexts.get(model.uri.toString())?.();

/** Monaco wants #rrggbb (rules) or #rrggbbaa (colours); theme files sometimes carry alpha. */
const rgb = (hex: string | undefined, fallback = '#888888') =>
    /^#[0-9a-f]{6}/i.test(hex ?? '') ? hex!.slice(0, 7) : fallback;
const rgba = (hex: string | undefined, alpha: string) => `${rgb(hex)}${alpha}`;

export function defineAppThemes(monaco: typeof Monaco) {
    Object.values(THEMES).forEach((theme) => {
        const c = theme.colors;
        const isLight = theme.type === 'light';
        monaco.editor.defineTheme(`app-${theme.id}`, {
            base: isLight ? 'vs' : 'vs-dark',
            inherit: true,
            // Base themes style `*.sql` tokens explicitly, so both the generic and `.sql` forms are set.
            rules: (
                [
                    ['keyword', rgb(c['accent-primary']), 'bold'],
                    ['operator', rgb(c['text-secondary'])],
                    ['predefined', rgb(c['accent-hover'])],
                    ['string', isLight ? '#16794a' : '#7fd18b'],
                    ['number', isLight ? '#b45309' : '#f0b86e'],
                    ['comment', rgb(c['text-muted']), 'italic'],
                    ['delimiter', rgb(c['text-secondary'])],
                    ['identifier', rgb(c['text-primary'])],
                ] as const
            ).flatMap(([token, color, fontStyle]) =>
                [token, `${token}.sql`].map((name) => ({ token: name, foreground: color.slice(1), fontStyle }))
            ),
            colors: {
                'editor.background': rgb(c['bg-primary']),
                'editor.foreground': rgb(c['text-primary']),
                'editorCursor.foreground': rgb(c['accent-primary']),
                'editor.lineHighlightBackground': rgba(c['bg-tertiary'], '66'),
                'editor.lineHighlightBorder': '#00000000',
                'editorLineNumber.foreground': rgba(c['text-muted'], 'aa'),
                'editorLineNumber.activeForeground': rgb(c['text-primary']),
                'editorIndentGuide.background1': rgba(c['border-color'], '80'),
                'editor.selectionBackground': rgba(c['accent-primary'], '40'),
                'editor.inactiveSelectionBackground': rgba(c['accent-primary'], '20'),
                'editorGutter.background': rgb(c['bg-primary']),
                'editorWidget.background': rgb(c['bg-secondary']),
                'editorWidget.border': rgb(c['border-color']),
                'editorSuggestWidget.background': rgb(c['bg-secondary']),
                'editorSuggestWidget.border': rgb(c['border-color']),
                'editorSuggestWidget.selectedBackground': rgba(c['accent-primary'], '30'),
                'editorSuggestWidget.highlightForeground': rgb(c['accent-primary']),
                'editorCodeLens.foreground': rgb(c['accent-primary']),
                'editorBracketMatch.background': rgba(c['accent-primary'], '25'),
                'editorBracketMatch.border': rgba(c['accent-primary'], '80'),
                'scrollbarSlider.background': rgba(c['text-muted'], '30'),
                'scrollbarSlider.hoverBackground': rgba(c['text-muted'], '50'),
                'minimap.background': rgb(c['bg-primary']),
                'stickyScroll.background': rgb(c['bg-secondary']),
            },
        });
    });
}

export function registerSqlProviders(monaco: typeof Monaco) {
    if (registered) return;
    registered = true;
    const { CompletionItemKind, CompletionItemInsertTextRule } = monaco.languages;

    monaco.languages.registerCompletionItemProvider('sql', {
        triggerCharacters: ['.'],
        provideCompletionItems: async (model, position) => {
            const ctx = contextFor(model);
            if (!ctx) return { suggestions: [] };

            const word = model.getWordUntilPosition(position);
            const range = new monaco.Range(position.lineNumber, word.startColumn, position.lineNumber, word.endColumn);
            const offset = model.getOffsetAt(position);
            const text = model.getValue();
            const statement = splitStatements(text).find((s) => s.start <= offset && offset <= s.end + 1)?.text ?? text;
            const refs = referencedTables(statement, ctx.tables);

            // `alias.` or `table.` → that table's columns only.
            const before = model.getValueInRange(
                new monaco.Range(position.lineNumber, 1, position.lineNumber, word.startColumn)
            );
            const qualifier = /([\w$]+)\.$/.exec(before)?.[1]?.toLowerCase();
            if (qualifier) {
                const table = refs.get(qualifier) ?? ctx.tables.find((t) => t.toLowerCase() === qualifier);
                if (!table) return { suggestions: [] };
                const columns = await ctx.getColumns(table).catch(() => []);
                return {
                    suggestions: columns.map((column) => ({
                        label: column,
                        kind: CompletionItemKind.Field,
                        detail: table,
                        insertText: column,
                        range,
                    })),
                };
            }

            const referenced = [...new Set(refs.values())];
            const columnLists = await Promise.all(
                referenced.map((table) =>
                    ctx
                        .getColumns(table)
                        .then((cols) => cols.map((col) => [table, col] as const))
                        .catch(() => [])
                )
            );

            const suggestions: Monaco.languages.CompletionItem[] = [
                ...columnLists.flat().map(([table, column]) => ({
                    label: { label: column, description: table },
                    kind: CompletionItemKind.Field,
                    insertText: column,
                    sortText: `0${column}`,
                    range,
                })),
                ...ctx.tables.map((table) => ({
                    label: { label: table, description: 'table' },
                    kind: CompletionItemKind.Struct,
                    insertText: table,
                    sortText: `1${table}`,
                    range,
                })),
                ...SQL_KEYWORDS.map((keyword) => ({
                    label: keyword,
                    kind: CompletionItemKind.Keyword,
                    insertText: keyword,
                    sortText: `2${keyword}`,
                    range,
                })),
                ...functionsFor(ctx.dbType).map((fn) => ({
                    label: { label: fn, description: 'function' },
                    kind: CompletionItemKind.Function,
                    insertText: `${fn}($0)`,
                    insertTextRules: CompletionItemInsertTextRule.InsertAsSnippet,
                    sortText: `3${fn}`,
                    range,
                })),
                {
                    label: { label: 'sel', description: 'SELECT … FROM … LIMIT' },
                    kind: CompletionItemKind.Snippet,
                    insertText: 'SELECT ${2:*}\nFROM ${1:table}\nLIMIT ${3:100};',
                    insertTextRules: CompletionItemInsertTextRule.InsertAsSnippet,
                    sortText: '4sel',
                    range,
                },
                {
                    label: { label: 'cnt', description: 'SELECT COUNT(*) FROM …' },
                    kind: CompletionItemKind.Snippet,
                    insertText: 'SELECT COUNT(*)\nFROM ${1:table};',
                    insertTextRules: CompletionItemInsertTextRule.InsertAsSnippet,
                    sortText: '4cnt',
                    range,
                },
                {
                    label: { label: 'join', description: 'JOIN … ON …' },
                    kind: CompletionItemKind.Snippet,
                    insertText: 'JOIN ${1:table} ${2:t} ON ${2:t}.${3:id} = ${4:other}.${5:id}',
                    insertTextRules: CompletionItemInsertTextRule.InsertAsSnippet,
                    sortText: '4join',
                    range,
                },
            ];
            return { suggestions };
        },
    });

    monaco.languages.registerCodeLensProvider('sql', {
        provideCodeLenses: (model) => {
            const ctx = contextFor(model);
            if (!ctx) return { lenses: [], dispose: () => {} };
            const lenses = splitStatements(model.getValue()).map((statement) => {
                const line = model.getPositionAt(statement.start).lineNumber;
                return {
                    range: new monaco.Range(line, 1, line, 1),
                    command: { id: ctx.runCommandId, title: '▶ Run', arguments: [statement.text] },
                };
            });
            return { lenses, dispose: () => {} };
        },
    });

    monaco.languages.registerDocumentFormattingEditProvider('sql', {
        provideDocumentFormattingEdits: async (model, options) => {
            const ctx = contextFor(model);
            const { format } = await import('sql-formatter');
            try {
                const formatted = format(model.getValue(), {
                    language: (ctx ? FORMATTER_LANGUAGE[ctx.dbType] : 'sql') as 'sql',
                    tabWidth: options.tabSize,
                    keywordCase: 'upper',
                    linesBetweenQueries: 2,
                });
                return [{ range: model.getFullModelRange(), text: formatted }];
            } catch {
                // Leave unparseable SQL untouched rather than mangling it.
                return [];
            }
        },
    });
}
