import React, { useState, useRef, useEffect } from 'react';
import Editor, { loader, type BeforeMount, type OnMount } from '@monaco-editor/react';
import * as monaco from 'monaco-editor/esm/vs/editor/editor.api.js';
import 'monaco-editor/esm/vs/basic-languages/sql/sql.contribution.js';
import EditorWorker from 'monaco-editor/esm/vs/editor/editor.worker.js?worker';
import { THEMES } from '../../utils/themeUtils';
import styles from '../../styles/MainLayout.module.css';
import { RiPlayLine, RiArrowDownSLine, RiFileCopyLine, RiDownloadLine, RiSaveLine, RiFunctions } from 'react-icons/ri';

// Bundle Monaco and its worker with the application. The default React loader
// downloads executable code from a public CDN, which violates the production
// CSP and makes the editor depend on network availability.
(self as typeof self & { MonacoEnvironment: { getWorker: () => Worker } }).MonacoEnvironment = {
    getWorker: () => new EditorWorker(),
};
loader.config({ monaco });

interface QueryEditorProps {
    value: string;
    onChange: (value: string) => void;
    onRunQuery: (query: string) => void;
    // New props
    selectedRowCount?: number;
    onCopy?: (format: 'CSV' | 'JSON') => void;
    onExport?: (format: 'CSV' | 'JSON') => void;
    theme?: string;
    tables?: string[]; // For autocomplete
    // Saved Query props
    onSaveQuery?: () => void;
    onSaveFunction?: () => void;
    onExportSql?: () => void;
    // For saved items - update instead of save
    onSaveChanges?: () => void;
    isSaved?: boolean;
}

const extractQueryAtLine = (model: monaco.editor.ITextModel | null, lineNumber: number): string | null => {
    if (!model) return null;
    const val = model.getValue();
    const semiIndices = [...val.matchAll(/;/g)].map((match) => match.index);
    const lineStartOff = model.getOffsetAt({ lineNumber: lineNumber, column: 1 });

    // Find nearest preceding ; (or -1)
    const start = semiIndices.filter((i: number) => i < lineStartOff).pop() ?? -1;

    // Find nearest succeeding ; (or end)
    let end = semiIndices.find((i: number) => i >= lineStartOff);
    if (end === undefined) end = val.length;

    const text = val.substring(start + 1, end).trim();
    return text || null;
};

export const QueryEditor: React.FC<QueryEditorProps> = ({
    value,
    onChange,
    onRunQuery,
    selectedRowCount = 0,
    onCopy,
    onExport,
    theme = 'midnight-blue',
    tables = [],
    onSaveQuery,
    onSaveFunction,
    onExportSql,
    onSaveChanges,
    isSaved = false,
}) => {
    // Monaco theme selection: use the app theme ID or fallback
    const editorTheme = `app-${theme}`;
    const providerRef = useRef<monaco.IDisposable | null>(null);
    const commandRef = useRef<monaco.IDisposable | null>(null);
    const completionProviderRef = useRef<monaco.IDisposable | null>(null);

    // Unique command ID for this editor instance to avoid collisions and stale closures
    const commandId = useRef('cmd.runQuery.' + crypto.randomUUID()).current;

    // Dropdown state
    const [activeDropdown, setActiveDropdown] = useState<'copy' | 'export' | null>(null);

    const handleBeforeMount: BeforeMount = (monacoApi) => {
        // Register all app themes in Monaco
        Object.values(THEMES).forEach((themeDefinition) => {
            monacoApi.editor.defineTheme(`app-${themeDefinition.id}`, {
                base: themeDefinition.type === 'light' ? 'vs' : 'vs-dark',
                inherit: true,
                rules: [],
                colors: {
                    'editor.background': themeDefinition.colors['bg-primary'],
                    'editor.foreground': themeDefinition.colors['text-primary'],
                    'editorCursor.foreground': themeDefinition.colors['accent-primary'],
                    'editor.lineHighlightBackground': themeDefinition.colors['bg-secondary'],
                    'editorLineNumber.foreground': themeDefinition.colors['text-muted'],
                    'editorLineNumber.activeForeground': themeDefinition.colors['text-primary'],
                    'editorIndentGuide.background': themeDefinition.colors['border-color'],
                    'editor.selectionBackground': themeDefinition.colors['accent-primary'] + '40', // 25% opacity
                },
            });
        });
    };

    const handleEditorChange = (val: string | undefined) => {
        if (val !== undefined) {
            onChange(val);
        }
    };

    const handleEditorDidMount: OnMount = (editor, monaco) => {
        if (commandRef.current) {
            commandRef.current.dispose();
        }

        commandRef.current = monaco.editor.addCommand({
            id: commandId,
            run: (_accessor: unknown, lineNumber: number) => {
                const model = editor.getModel();
                const query = extractQueryAtLine(model, lineNumber);
                if (query) {
                    onRunQuery(query);
                }
            },
        });

        // Register CodeLens Provider
        if (!providerRef.current) {
            providerRef.current = monaco.languages.registerCodeLensProvider('sql', {
                provideCodeLenses: function (model: monaco.editor.ITextModel) {
                    // Critical check: Only provide lenses if this model belongs to this editor instance.
                    if (editor.getModel() !== model) {
                        return { lenses: [], dispose: () => {} };
                    }

                    const fullText = model.getValue();
                    const lensRanges: Set<number> = new Set();

                    // Pass 1: Add lens at first non-whitespace line
                    const firstContent = fullText.match(/\S/);
                    if (firstContent && firstContent.index !== undefined) {
                        const p = model.getPositionAt(firstContent.index);
                        lensRanges.add(p.lineNumber);
                    }

                    // Pass 2: Add lens after every semi-colon
                    let match;
                    const re = /;/g;
                    while ((match = re.exec(fullText)) !== null) {
                        const nextCharIdx = match.index + 1;
                        if (nextCharIdx >= fullText.length) continue;

                        const remaining = fullText.substring(nextCharIdx);
                        const nextContentMatch = remaining.match(/\S/);

                        if (nextContentMatch && nextContentMatch.index !== undefined) {
                            const absIndex = nextCharIdx + nextContentMatch.index;
                            const p = model.getPositionAt(absIndex);
                            lensRanges.add(p.lineNumber);
                        }
                    }

                    return {
                        lenses: Array.from(lensRanges).map((line) => ({
                            range: {
                                startLineNumber: line,
                                startColumn: 1,
                                endLineNumber: line,
                                endColumn: 1,
                            },
                            command: {
                                id: commandId,
                                title: '▶ Run',
                                arguments: [line],
                            },
                        })),
                        dispose: () => {},
                    };
                },
                resolveCodeLens: function (_model: monaco.editor.ITextModel, codeLens: monaco.languages.CodeLens) {
                    return codeLens;
                },
            });
        }

        // Register SQL Completion Provider
        if (!completionProviderRef.current) {
            const sqlKeywords = [
                'SELECT',
                'FROM',
                'WHERE',
                'INSERT',
                'INTO',
                'VALUES',
                'UPDATE',
                'SET',
                'DELETE',
                'CREATE',
                'TABLE',
                'DROP',
                'ALTER',
                'ADD',
                'COLUMN',
                'INDEX',
                'JOIN',
                'LEFT',
                'RIGHT',
                'INNER',
                'OUTER',
                'ON',
                'AND',
                'OR',
                'NOT',
                'NULL',
                'IS',
                'IN',
                'LIKE',
                'BETWEEN',
                'ORDER',
                'BY',
                'ASC',
                'DESC',
                'GROUP',
                'HAVING',
                'LIMIT',
                'OFFSET',
                'DISTINCT',
                'AS',
                'COUNT',
                'SUM',
                'AVG',
                'MAX',
                'MIN',
                'CASE',
                'WHEN',
                'THEN',
                'ELSE',
                'END',
                'UNION',
                'ALL',
                'EXISTS',
                'PRIMARY',
                'KEY',
                'FOREIGN',
                'REFERENCES',
                'CASCADE',
                'TRUNCATE',
                'EXPLAIN',
                'SHOW',
                'DESCRIBE',
                'USE',
                'DATABASE',
                'SCHEMA',
            ];

            completionProviderRef.current = monaco.languages.registerCompletionItemProvider('sql', {
                provideCompletionItems: (model: monaco.editor.ITextModel, position: monaco.Position) => {
                    const word = model.getWordUntilPosition(position);
                    const range = {
                        startLineNumber: position.lineNumber,
                        endLineNumber: position.lineNumber,
                        startColumn: word.startColumn,
                        endColumn: word.endColumn,
                    };

                    const suggestions: monaco.languages.CompletionItem[] = [];

                    // Add SQL keywords
                    sqlKeywords.forEach((kw) => {
                        suggestions.push({
                            label: kw,
                            kind: monaco.languages.CompletionItemKind.Keyword,
                            insertText: kw,
                            range: range,
                            detail: 'SQL Keyword',
                        });
                    });

                    // Add table names
                    tables.forEach((tableName) => {
                        suggestions.push({
                            label: tableName,
                            kind: monaco.languages.CompletionItemKind.Class,
                            insertText: tableName,
                            range: range,
                            detail: 'Table',
                        });
                    });

                    return { suggestions };
                },
            });
        }
    };

    // Cleanup
    useEffect(() => {
        return () => {
            if (providerRef.current) {
                providerRef.current.dispose();
            }
            if (commandRef.current) {
                commandRef.current.dispose();
            }
            if (completionProviderRef.current) {
                completionProviderRef.current.dispose();
            }
        };
    }, []);

    // Close dropdowns
    useEffect(() => {
        const handleClick = () => setActiveDropdown(null);
        window.addEventListener('click', handleClick);
        return () => window.removeEventListener('click', handleClick);
    }, []);

    return (
        <div style={{ display: 'flex', flexDirection: 'column', height: '100%' }}>
            {/* Top Toolbar */}
            <div
                style={{
                    padding: '0.5rem 1rem',
                    borderBottom: '1px solid var(--border-color)',
                    backgroundColor: 'var(--bg-secondary)',
                    display: 'flex',
                    justifyContent: 'space-between',
                    alignItems: 'center',
                    userSelect: 'none',
                }}
            >
                <div style={{ display: 'flex', gap: '0.5rem', alignItems: 'center' }}>
                    <button
                        className={styles.primaryBtn}
                        onClick={() => onRunQuery(value)}
                        title="Run all queries (Ctrl+Enter)"
                    >
                        <RiPlayLine size={14} fill="currentColor" /> Run All
                    </button>

                    {selectedRowCount > 0 && (
                        <>
                            <div className={styles.verticalDivider} style={{ height: '20px', margin: '0 0.5rem' }} />

                            <div
                                style={{ position: 'relative', display: 'inline-block' }}
                                onClick={(e) => e.stopPropagation()}
                            >
                                <button
                                    className={styles.outlineBtn}
                                    onClick={() => setActiveDropdown(activeDropdown === 'copy' ? null : 'copy')}
                                    style={{ display: 'flex', alignItems: 'center', gap: '0.5rem' }}
                                >
                                    <RiFileCopyLine size={14} /> Copy Selected ({selectedRowCount}){' '}
                                    <RiArrowDownSLine size={12} />
                                </button>
                                {activeDropdown === 'copy' && (
                                    <div
                                        className={styles.dropdownMenu}
                                        style={{
                                            position: 'absolute',
                                            top: '100%',
                                            left: 0,
                                            marginTop: '4px',
                                            backgroundColor: 'var(--bg-primary)',
                                            border: '1px solid var(--border-color)',
                                            borderRadius: '4px',
                                            zIndex: 100,
                                            width: '120px',
                                            boxShadow: '0 4px 6px -1px rgba(0, 0, 0, 0.1)',
                                        }}
                                    >
                                        <div
                                            style={{ padding: '8px 12px', cursor: 'pointer', fontSize: '0.9rem' }}
                                            className={styles.dropdownItem}
                                            onClick={() => {
                                                onCopy?.('CSV');
                                                setActiveDropdown(null);
                                            }}
                                        >
                                            As CSV
                                        </div>
                                        <div
                                            style={{ padding: '8px 12px', cursor: 'pointer', fontSize: '0.9rem' }}
                                            className={styles.dropdownItem}
                                            onClick={() => {
                                                onCopy?.('JSON');
                                                setActiveDropdown(null);
                                            }}
                                        >
                                            As JSON
                                        </div>
                                    </div>
                                )}
                            </div>

                            <div
                                style={{ position: 'relative', display: 'inline-block' }}
                                onClick={(e) => e.stopPropagation()}
                            >
                                <button
                                    className={styles.outlineBtn}
                                    onClick={() => setActiveDropdown(activeDropdown === 'export' ? null : 'export')}
                                    style={{ display: 'flex', alignItems: 'center', gap: '0.5rem' }}
                                >
                                    <RiDownloadLine size={14} /> Export Selected ({selectedRowCount}){' '}
                                    <RiArrowDownSLine size={12} />
                                </button>
                                {activeDropdown === 'export' && (
                                    <div
                                        className={styles.dropdownMenu}
                                        style={{
                                            position: 'absolute',
                                            top: '100%',
                                            left: 0,
                                            marginTop: '4px',
                                            backgroundColor: 'var(--bg-primary)',
                                            border: '1px solid var(--border-color)',
                                            borderRadius: '4px',
                                            zIndex: 100,
                                            width: '120px',
                                            boxShadow: '0 4px 6px -1px rgba(0, 0, 0, 0.1)',
                                        }}
                                    >
                                        <div
                                            style={{ padding: '8px 12px', cursor: 'pointer', fontSize: '0.9rem' }}
                                            className={styles.dropdownItem}
                                            onClick={() => {
                                                onExport?.('CSV');
                                                setActiveDropdown(null);
                                            }}
                                        >
                                            As CSV
                                        </div>
                                        <div
                                            style={{ padding: '8px 12px', cursor: 'pointer', fontSize: '0.9rem' }}
                                            className={styles.dropdownItem}
                                            onClick={() => {
                                                onExport?.('JSON');
                                                setActiveDropdown(null);
                                            }}
                                        >
                                            As JSON
                                        </div>
                                    </div>
                                )}
                            </div>
                        </>
                    )}
                </div>

                <div style={{ display: 'flex', gap: '0.5rem', alignItems: 'center' }}>
                    {isSaved && onSaveChanges ? (
                        <button className={styles.toolbarBtn} onClick={onSaveChanges} title="Save Changes">
                            <RiSaveLine size={14} /> Save
                        </button>
                    ) : (
                        <>
                            {onSaveQuery && (
                                <button className={styles.toolbarBtn} onClick={onSaveQuery} title="Save Query">
                                    <RiSaveLine size={14} /> Save Query
                                </button>
                            )}
                            {onSaveFunction && (
                                <button className={styles.toolbarBtn} onClick={onSaveFunction} title="Save Function">
                                    <RiFunctions size={14} /> Save Function
                                </button>
                            )}
                        </>
                    )}
                    {onExportSql && (
                        <button className={styles.toolbarBtn} onClick={onExportSql} title="Export as .sql">
                            <RiDownloadLine size={14} /> Export
                        </button>
                    )}
                </div>
            </div>

            <div style={{ flex: 1, overflow: 'hidden' }}>
                <Editor
                    height="100%"
                    defaultLanguage="sql"
                    value={value}
                    theme={editorTheme}
                    beforeMount={handleBeforeMount}
                    onMount={handleEditorDidMount}
                    onChange={handleEditorChange}
                    options={{
                        minimap: { enabled: false },
                        scrollBeyondLastLine: false,
                        fontSize: 14,
                        automaticLayout: true,
                        lineNumbers: 'on',
                        padding: { top: 10 },
                        glyphMargin: false,
                        codeLens: true,
                    }}
                />
            </div>
        </div>
    );
};
