import React, { useMemo, useRef, useState } from 'react';
import Editor, { loader, type BeforeMount, type OnMount } from '@monaco-editor/react';
import * as monaco from 'monaco-editor/esm/vs/editor/editor.api.js';
// editor.api.js is only the core; this adds the standard features (suggest, find, folding,
// code lens, formatting, sticky scroll, command palette, …) to the same instance.
import 'monaco-editor/esm/vs/editor/edcore.main.js';
import 'monaco-editor/esm/vs/basic-languages/sql/sql.contribution.js';
import EditorWorker from 'monaco-editor/esm/vs/editor/editor.worker.js?worker';
import {
    RiAlignLeft,
    RiDatabase2Line,
    RiDownloadLine,
    RiPlayFill,
    RiPlayListLine,
    RiSaveLine,
    RiShieldFlashLine,
} from 'react-icons/ri';
import { type DbType } from '../../types';
import { DIALECT_LABEL } from '../../features/sql/completion';
import { splitStatements, statementAt } from '../../features/sql/statements';
import { Spinner } from '../common/Spinner';
import styles from '../../styles/QueryEditor.module.css';
import { bindModel, defineAppThemes, registerSqlProviders } from './sqlLanguage';

// Bundle Monaco and its worker with the application. The default React loader
// downloads executable code from a public CDN, which violates the production
// CSP and makes the editor depend on network availability.
(self as typeof self & { MonacoEnvironment: { getWorker: () => Worker } }).MonacoEnvironment = {
    getWorker: () => new EditorWorker(),
};
loader.config({ monaco });

const isMac = typeof navigator !== 'undefined' && /Mac/i.test(navigator.platform);
const MOD = isMac ? '⌘' : 'Ctrl';

interface QueryBudget {
    timeoutSeconds: number;
    rowLimit: number;
    resultLimitBytes: number;
}

interface QueryEditorProps {
    value: string;
    onChange: (value: string) => void;
    onRunQuery: (query: string) => void;
    theme?: string;
    tables?: string[];
    dbType?: DbType;
    connectionName?: string;
    databaseName?: string;
    /** Column names for a table, used for completions (cached by the caller). */
    getColumns?: (table: string) => Promise<string[]>;
    isRunning?: boolean;
    budget?: QueryBudget;
    onRelaxLimits?: () => void;
    onSaveQuery?: () => void;
    onExportSql?: () => void;
    onSaveChanges?: () => void;
    isSaved?: boolean;
}

interface CursorInfo {
    line: number;
    column: number;
    selected: number;
}

export const QueryEditor: React.FC<QueryEditorProps> = ({
    value,
    onChange,
    onRunQuery,
    theme = 'midnight-blue',
    tables = [],
    dbType = 'postgres',
    connectionName,
    databaseName,
    getColumns,
    isRunning = false,
    budget,
    onRelaxLimits,
    onSaveQuery,
    onExportSql,
    onSaveChanges,
    isSaved = false,
}) => {
    const editorRef = useRef<monaco.editor.IStandaloneCodeEditor | null>(null);
    const decorationsRef = useRef<monaco.editor.IEditorDecorationsCollection | null>(null);
    const runCommandId = useRef(`db.runStatement.${crypto.randomUUID()}`).current;
    const [cursor, setCursor] = useState<CursorInfo>({ line: 1, column: 1, selected: 0 });

    // Latest props for Monaco callbacks, which are registered once per editor.
    const latest = useRef({ onRunQuery, tables, dbType, getColumns, onSaveChanges, onSaveQuery, isSaved, isRunning });
    latest.current = { onRunQuery, tables, dbType, getColumns, onSaveChanges, onSaveQuery, isSaved, isRunning };

    const statementCount = useMemo(() => splitStatements(value).length, [value]);

    const runQuery = (query: string | null | undefined) => {
        if (query?.trim() && !latest.current.isRunning) latest.current.onRunQuery(query);
    };

    /** Selection if there is one, otherwise the statement under the cursor. */
    const runCurrent = () => {
        const editor = editorRef.current;
        const model = editor?.getModel();
        if (!editor || !model) return;
        const selection = editor.getSelection();
        if (selection && !selection.isEmpty()) {
            runQuery(model.getValueInRange(selection));
            return;
        }
        const offset = model.getOffsetAt(editor.getPosition() ?? { lineNumber: 1, column: 1 });
        runQuery(statementAt(splitStatements(model.getValue()), offset)?.text);
    };

    const runAll = () => runQuery(editorRef.current?.getModel()?.getValue());

    const save = () => {
        const { isSaved: saved, onSaveChanges: update, onSaveQuery: create } = latest.current;
        (saved && update ? update : create)?.();
    };

    const format = () => void editorRef.current?.getAction('editor.action.formatDocument')?.run();

    /** Tints the statement that Run would execute, with an accent bar in the gutter. */
    const highlightCurrentStatement = () => {
        const editor = editorRef.current;
        const model = editor?.getModel();
        if (!editor || !model) return;
        const selection = editor.getSelection();
        const statements = splitStatements(model.getValue());
        const current =
            selection && selection.isEmpty() && statements.length > 1
                ? statementAt(statements, model.getOffsetAt(selection.getPosition()))
                : null;
        const decorations: monaco.editor.IModelDeltaDecoration[] = current
            ? [
                  {
                      range: monaco.Range.fromPositions(
                          model.getPositionAt(current.start),
                          model.getPositionAt(current.end)
                      ),
                      options: {
                          isWholeLine: true,
                          className: 'db-current-statement',
                          linesDecorationsClassName: 'db-current-statement-gutter',
                      },
                  },
              ]
            : [];
        decorationsRef.current?.set(decorations);
    };

    const handleBeforeMount: BeforeMount = (monacoApi) => {
        defineAppThemes(monacoApi);
        registerSqlProviders(monacoApi);
    };

    const handleMount: OnMount = (editor, monacoApi) => {
        editorRef.current = editor;
        decorationsRef.current = editor.createDecorationsCollection();
        const model = editor.getModel();
        const { KeyMod, KeyCode } = monacoApi;

        const command = monacoApi.editor.addCommand({
            id: runCommandId,
            run: (_accessor: unknown, statement: string) => runQuery(statement),
        });
        const actions = [
            editor.addAction({
                id: 'db.run',
                label: 'Run Statement or Selection',
                keybindings: [KeyMod.CtrlCmd | KeyCode.Enter],
                contextMenuGroupId: 'navigation',
                contextMenuOrder: 1,
                run: runCurrent,
            }),
            editor.addAction({
                id: 'db.runAll',
                label: 'Run All Statements',
                keybindings: [KeyMod.CtrlCmd | KeyMod.Shift | KeyCode.Enter],
                contextMenuGroupId: 'navigation',
                contextMenuOrder: 2,
                run: runAll,
            }),
            editor.addAction({
                id: 'db.save',
                label: 'Save Query',
                keybindings: [KeyMod.CtrlCmd | KeyCode.KeyS],
                run: save,
            }),
        ];

        const unbind = model
            ? bindModel(model, () => ({
                  dbType: latest.current.dbType,
                  tables: latest.current.tables,
                  getColumns: latest.current.getColumns ?? (async () => []),
                  runCommandId,
              }))
            : () => {};

        const cursorListener = editor.onDidChangeCursorSelection((event) => {
            const selection = event.selection;
            setCursor({
                line: selection.positionLineNumber,
                column: selection.positionColumn,
                selected: model?.getValueInRange(selection).length ?? 0,
            });
            highlightCurrentStatement();
        });
        const contentListener = editor.onDidChangeModelContent(highlightCurrentStatement);

        // Tear down with the editor itself (the React wrapper disposes it on unmount).
        const disposers = [
            () => command.dispose(),
            ...actions.map((action) => () => action.dispose()),
            unbind,
            () => cursorListener.dispose(),
            () => contentListener.dispose(),
        ];
        editor.onDidDispose(() => disposers.forEach((dispose) => dispose()));
        editor.focus();
    };

    const saveLabel = isSaved && onSaveChanges ? 'Save' : 'Save query';
    const canSave = (isSaved && onSaveChanges) || onSaveQuery;

    return (
        <div className={styles.editor}>
            <div className={styles.toolbar}>
                <div className={styles.group}>
                    <button
                        type="button"
                        className={styles.runButton}
                        onClick={runCurrent}
                        disabled={isRunning}
                        title={`Run the selection or the statement at the cursor (${MOD}+Enter)`}
                    >
                        {isRunning ? <Spinner size={13} /> : <RiPlayFill size={15} />}
                        {isRunning ? 'Running…' : 'Run'}
                        <kbd>{MOD}↵</kbd>
                    </button>
                    <button
                        type="button"
                        className={styles.button}
                        onClick={runAll}
                        disabled={isRunning}
                        title={`Run every statement in the editor (${MOD}+Shift+Enter)`}
                    >
                        <RiPlayListLine size={15} />
                        Run all
                    </button>
                    <span className={styles.divider} />
                    <button type="button" className={styles.button} onClick={format} title="Format SQL (Shift+Alt+F)">
                        <RiAlignLeft size={15} />
                        Format
                    </button>
                    <span className={styles.divider} />
                    {canSave && (
                        <button
                            type="button"
                            className={styles.button}
                            onClick={save}
                            title={`${saveLabel} (${MOD}+S)`}
                        >
                            <RiSaveLine size={15} />
                            {saveLabel}
                        </button>
                    )}
                    {onExportSql && (
                        <button
                            type="button"
                            className={styles.iconButton}
                            onClick={onExportSql}
                            title="Export as .sql file"
                            aria-label="Export as .sql file"
                        >
                            <RiDownloadLine size={15} />
                        </button>
                    )}
                </div>

                <div className={styles.group}>
                    {budget && (
                        <button
                            type="button"
                            className={styles.budget}
                            onClick={onRelaxLimits}
                            disabled={!onRelaxLimits || isRunning}
                            title="Per-run safety budget. Click to run once with relaxed limits (15 min, 100,000 rows, 100 MiB)."
                        >
                            <RiShieldFlashLine size={14} />
                            {budget.timeoutSeconds}s · {budget.rowLimit.toLocaleString()} rows ·{' '}
                            {Math.round(budget.resultLimitBytes / (1024 * 1024))} MiB
                        </button>
                    )}
                    {(connectionName || databaseName) && (
                        <span className={styles.context} title="Queries run against this connection and database">
                            <RiDatabase2Line size={14} />
                            {connectionName}
                            {connectionName && databaseName && <span className={styles.contextSep}>/</span>}
                            {databaseName && <strong>{databaseName}</strong>}
                        </span>
                    )}
                </div>
            </div>

            <div className={styles.surface}>
                <Editor
                    height="100%"
                    defaultLanguage="sql"
                    value={value}
                    theme={`app-${theme}`}
                    beforeMount={handleBeforeMount}
                    onMount={handleMount}
                    onChange={(next) => next !== undefined && onChange(next)}
                    loading={<Spinner size={22} label="Loading editor" />}
                    options={{
                        fontFamily: "'JetBrains Mono', 'Fira Code', 'Cascadia Code', Menlo, Consolas, monospace",
                        fontLigatures: true,
                        fontSize: 13.5,
                        lineHeight: 21,
                        tabSize: 4,
                        padding: { top: 12, bottom: 12 },
                        automaticLayout: true,
                        scrollBeyondLastLine: false,
                        smoothScrolling: true,
                        cursorBlinking: 'smooth',
                        cursorSmoothCaretAnimation: 'on',
                        renderLineHighlight: 'all',
                        lineNumbersMinChars: 3,
                        glyphMargin: false,
                        folding: true,
                        codeLens: true,
                        minimap: { enabled: true, renderCharacters: false, maxColumn: 80, showSlider: 'mouseover' },
                        stickyScroll: { enabled: true },
                        bracketPairColorization: { enabled: true },
                        guides: { bracketPairs: 'active', indentation: true },
                        quickSuggestions: { other: true, comments: false, strings: false },
                        suggest: { showWords: false, preview: true },
                        wordBasedSuggestions: 'off',
                        fixedOverflowWidgets: true,
                        scrollbar: { verticalScrollbarSize: 10, horizontalScrollbarSize: 10 },
                    }}
                />
            </div>

            <div className={styles.statusBar}>
                <span>
                    Ln {cursor.line}, Col {cursor.column}
                </span>
                {cursor.selected > 0 && <span>{cursor.selected.toLocaleString()} selected</span>}
                <span>
                    {statementCount} {statementCount === 1 ? 'statement' : 'statements'}
                </span>
                <span className={styles.statusSpacer} />
                <span className={styles.hints}>
                    <kbd>{MOD}↵</kbd> run <kbd>{MOD}⇧↵</kbd> run all <kbd>⇧Alt F</kbd> format <kbd>F1</kbd> commands
                </span>
                <span className={styles.dialect}>{DIALECT_LABEL[dbType]}</span>
            </div>
        </div>
    );
};
