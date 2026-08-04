import { invoke, type InvokeArgs } from '@tauri-apps/api/core';

/**
 * The only renderer boundary allowed to invoke a Tauri command directly.
 * Feature clients wrap this function so command names and payloads remain
 * reviewable and contract-testable.
 */
export function invokeCommand<TResult>(command: string, args?: object): Promise<TResult> {
    return invoke<TResult>(command, args as InvokeArgs | undefined);
}
