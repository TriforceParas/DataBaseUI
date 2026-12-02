/**
 * UI State Types
 *
 * Types for tab management, pagination, and data display state.
 */

import { type QueryResult } from './api';

export interface TabResult {
    data: QueryResult | null;
    allData?: QueryResult[];
    loading: boolean;
    error: string | null;
    /** Wall-clock time of the last query run, measured in the app. */
    durationMs?: number;
}

export interface SortState {
    column: string;
    direction: 'ASC' | 'DESC';
}

export interface TabItem {
    id: string;
    type: string;
    title: string;
    isPreview?: boolean;
    savedQueryId?: number;
    databaseName?: string;
}

export interface PaginationState {
    page: number;
    pageSize: number;
    total: number;
}

export interface ThemeDefinition {
    id: string;
    name: string;
    type: string;
    colors: Record<string, string>;
}

export interface ToastMessage {
    id: string;
    title: string;
    message: string;
    filePath?: string;
    type?: 'success' | 'error' | 'info';
}

// Aliases for compatibility
export type Tab = TabItem;
export type TableDataState = TabResult;
