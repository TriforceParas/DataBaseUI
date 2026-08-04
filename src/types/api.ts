/**
 * API Response Types
 *
 * Types for backend API responses, pending changes, and batch operations.
 */

import { type Tag } from './models';

export interface QueryResult {
    columns: string[];
    rows: string[][];
    duration_ms?: number;
}

interface PendingChangeBase {
    tableName: string;
    rowIndex: number;
    rowData: unknown;
    column?: string;
    oldValue?: string | null;
    newValue?: string | null;
    identifier?: RowIdentifier;
    updates?: CellUpdate[];
    insert_values?: Record<string, string | null>;
    generatedSql?: string;
}

export interface InsertPendingChange extends PendingChangeBase {
    type: 'INSERT';
    rowData: string[];
    insert_values?: Record<string, string | null>;
}

export interface UpdatePendingChange extends PendingChangeBase {
    type: 'UPDATE';
    rowData: string[];
    column: string;
    oldValue: string | null;
    newValue: string | null;
    identifier?: RowIdentifier;
    updates?: CellUpdate[];
    generatedSql?: string;
}

export interface DeletePendingChange extends PendingChangeBase {
    type: 'DELETE';
    rowData: string[];
    identifier?: RowIdentifier;
    generatedSql?: string;
}

export interface SchemaPendingChange extends PendingChangeBase {
    type: 'ADD_COLUMN' | 'DROP_COLUMN';
    column: string;
    rowData: unknown;
    generatedSql: string;
}

export type PendingChange = InsertPendingChange | UpdatePendingChange | DeletePendingChange | SchemaPendingChange;

export interface RowIdentifier {
    columns: string[];
    values: (string | null)[];
}

export interface CellUpdate {
    column: string;
    value: string | null;
}

export interface BatchChange {
    operation: 'UPDATE' | 'DELETE' | 'INSERT';
    table_name: string;
    identifier?: RowIdentifier;
    updates?: CellUpdate[];
    insert_values?: Record<string, string | null>;
}

export interface PreviewOperation {
    operation: 'UPDATE' | 'DELETE' | 'INSERT';
    parameterized_sql: string;
    parameter_count: number;
}

export interface ChangeImpactPreview {
    change_count: number;
    insert_count: number;
    update_count: number;
    delete_count: number;
    affected_row_estimate: number;
    estimate_is_snapshot: boolean;
    constraint_count: number;
    trigger_count: number;
    transaction_boundary: string;
    lock_risk: 'low' | 'medium' | 'high';
    cancellation_behavior: string;
    operations: PreviewOperation[];
    limitations: string[];
}

export interface LogEntry {
    id: string;
    time: string;
    status: 'Success' | 'Error';
    level: 'info' | 'warn' | 'error';
    event: string;
    component: string;
    outcome: 'success' | 'error' | 'cancelled';
    correlationId: string;
    errorCode?: string;
    durationMs?: number;
    rows?: number;
}

export interface TagGroupView {
    tag: Tag;
    tables: string[];
}

export interface SidebarView {
    groups: TagGroupView[];
    untagged: string[];
    databases: string[];
}

// Alias for compatibility
export type SystemLog = LogEntry;
