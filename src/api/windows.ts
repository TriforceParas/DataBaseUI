import { invokeCommand } from './client';

export interface WindowErrorPayload {
    title: string;
    message: string;
}

export const openErrorWindow = (title: string, message: string) =>
    invokeCommand<void>('open_error_window', { title, message });

export const takeWindowError = () => invokeCommand<WindowErrorPayload | null>('take_window_error');

export const openConnectionWorkspace = (connectionId: number, credentials?: { username: string; password: string }) =>
    invokeCommand<void>('open_connection_window', {
        connectionId,
        username: credentials?.username ?? null,
        password: credentials?.password ?? null,
    });

export const openLoadingWindow = () => invokeCommand<void>('open_loading_window');

export const closeLoadingWindow = () => invokeCommand<void>('close_loading_window');
