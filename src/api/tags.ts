import { invokeCommand } from './client';
import { type TableTag, type Tag } from '../types';

export const getTags = (connectionId?: number, databaseName?: string) =>
    invokeCommand<Tag[]>('get_tags', { connectionId, databaseName });

export const createTag = (name: string, color: string, connectionId?: number, databaseName?: string) =>
    invokeCommand<number>('create_tag', { name, color, connectionId, databaseName });

export const updateTag = (id: number, name: string, color: string) =>
    invokeCommand<void>('update_tag', { id, name, color });

export const deleteTag = (id: number) => invokeCommand<void>('delete_tag', { id });

export const assignTag = (connectionId: number, databaseName: string, tableName: string, tagId: number) =>
    invokeCommand<void>('assign_tag', { connectionId, databaseName, tableName, tagId });

export const removeTagFromTable = (connectionId: number, databaseName: string, tableName: string, tagId: number) =>
    invokeCommand<void>('remove_tag_from_table', { connectionId, databaseName, tableName, tagId });

export const getTableTags = (connectionId: number, databaseName: string) =>
    invokeCommand<TableTag[]>('get_table_tags', { connectionId, databaseName });
