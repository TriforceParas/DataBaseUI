import { invokeCommand } from './client';
import { type SidebarView } from '../types';

export interface SidebarViewInput {
    connectionId: number;
    connectionString?: string;
    databaseName?: string;
    searchQuery?: string;
}

export const getSidebarView = (input: SidebarViewInput) => invokeCommand<SidebarView>('get_sidebar_view', input);
