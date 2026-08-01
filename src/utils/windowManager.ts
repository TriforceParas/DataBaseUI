/**
 * Window Management Utilities
 * 
 * Handles creation and management of Tauri windows for connections,
 * credential prompts, errors, and vault views.
 */

import { WebviewWindow } from '@tauri-apps/api/webviewWindow';
import { invoke } from '@tauri-apps/api/core';

export const openConnectionWindow = async (connectionId?: number) => {
    const label = connectionId ? `connection-${connectionId}` : 'connection-new';
    const url = connectionId ? `/?window=connection&id=${connectionId}` : '/?window=connection';

    const existing = await WebviewWindow.getByLabel(label);
    if (existing) {
        await existing.setFocus();
        return;
    }

    const webview = new WebviewWindow(label, {
        url,
        title: connectionId ? 'Edit Connection' : 'New Connection',
        width: 800,
        height: 700,
        resizable: true,
        center: true
    });

    webview.once('tauri://created', function () {});
    webview.once('tauri://error', function (e) {
        console.error("Error creating window", e);
    });
};

export const openVaultWindow = async () => {
    const label = 'vault-window';
    const existing = await WebviewWindow.getByLabel(label);
    if (existing) {
        await existing.setFocus();
        return;
    }

    new WebviewWindow(label, {
        url: '/?window=vault',
        title: 'Credential Vault',
        width: 800,
        height: 600,
        resizable: true,
        center: true
    });
};

export const openErrorWindow = async (title: string, message: string) => {
    await invoke('open_error_window', { title, message });
};

export const openCredentialPromptWindow = async (connectionId: number, name: string) => {
    const label = `credential-prompt-${connectionId}`;
    const existing = await WebviewWindow.getByLabel(label);
    if (existing) {
        await existing.setFocus();
        return;
    }

    new WebviewWindow(label, {
        url: `/?window=credential-prompt&connectionId=${connectionId}&name=${encodeURIComponent(name)}`,
        title: 'Authentication Required',
        width: 400,
        height: 500,
        resizable: false,
        center: true
    });
};
