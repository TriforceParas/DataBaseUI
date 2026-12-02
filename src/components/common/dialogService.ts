import type React from 'react';

/**
 * In-app replacements for window.alert/confirm/prompt.
 *
 * The browser dialogs are unreliable in this desktop shell: tauri-plugin-dialog replaces
 * `window.confirm` with an async function (a Promise is always truthy, so `if (!confirm())`
 * never cancels) and macOS WebKit does not implement `window.prompt` at all. These helpers
 * return promises and render inside the current window, so they behave the same everywhere.
 */

export interface BaseOptions {
    title: string;
    message: React.ReactNode;
    confirmLabel?: string;
    cancelLabel?: string;
    /** Styles the confirm button as destructive. */
    danger?: boolean;
}

export interface TypedOptions extends BaseOptions {
    /** The user must type exactly this text before the confirm button enables. */
    expected: string;
}

export type DialogRequest =
    | { id: number; kind: 'alert'; options: BaseOptions; resolve: (value: void) => void }
    | { id: number; kind: 'confirm'; options: BaseOptions; resolve: (value: boolean) => void }
    | { id: number; kind: 'typed'; options: TypedOptions; resolve: (value: boolean) => void };

let queue: DialogRequest[] = [];
let nextId = 1;
const listeners = new Set<() => void>();

const emit = () => listeners.forEach((listener) => listener());
export const subscribe = (listener: () => void) => {
    listeners.add(listener);
    return () => listeners.delete(listener);
};
export const snapshot = () => queue[0] ?? null;

const enqueue = <T>(build: (id: number, resolve: (value: T) => void) => DialogRequest) =>
    new Promise<T>((resolve) => {
        queue = [...queue, build(nextId++, resolve)];
        emit();
    });

export const settle = (id: number) => {
    queue = queue.filter((request) => request.id !== id);
    emit();
};

export const alertDialog = (options: BaseOptions) =>
    enqueue<void>((id, resolve) => ({ id, kind: 'alert', options, resolve }));

export const confirmDialog = (options: BaseOptions) =>
    enqueue<boolean>((id, resolve) => ({ id, kind: 'confirm', options, resolve }));

/** Confirmation that requires typing an exact phrase (e.g. a production connection name). */
export const typedConfirmDialog = (options: TypedOptions) =>
    enqueue<boolean>((id, resolve) => ({ id, kind: 'typed', options, resolve }));
