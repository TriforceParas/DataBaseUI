import { invokeCommand } from './client';
import { type BatchChange, type CellUpdate, type ChangeImpactPreview, type RowIdentifier } from '../types';

export const updateRecord = (
    connectionString: string,
    tableName: string,
    identifier: RowIdentifier,
    updates: CellUpdate[]
) => invokeCommand<number>('update_record', { connectionString, tableName, identifier, updates });

export const deleteRecord = (connectionString: string, tableName: string, identifier: RowIdentifier) =>
    invokeCommand<number>('delete_record', { connectionString, tableName, identifier });

export const insertRecord = (connectionString: string, tableName: string, values: Record<string, string | null>) =>
    invokeCommand<number>('insert_record', { connectionString, tableName, values });

export const applyBatchChanges = (connectionString: string, changes: BatchChange[], operationId?: string) =>
    invokeCommand<number>('apply_batch_changes', {
        connectionString,
        changes,
        operationId: operationId || null,
    });

export const previewBatchChanges = (connectionString: string, changes: BatchChange[], operationId: string) =>
    invokeCommand<ChangeImpactPreview>('preview_batch_changes', { connectionString, changes, operationId });

export const cancelChangeOperation = (operationId: string) =>
    invokeCommand<void>('cancel_change_operation', { operationId });
