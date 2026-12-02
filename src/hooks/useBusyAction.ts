import { useCallback, useRef, useState } from 'react';

/**
 * Wraps a (possibly async) action so the UI can show it is running, e.g. a spinning refresh icon.
 * Repeated triggers while it runs are ignored, so impatient double-clicks don't queue reloads.
 */
export function useBusyAction(action: () => unknown) {
    const [busy, setBusy] = useState(false);
    const running = useRef(false);
    const latest = useRef(action);
    latest.current = action;

    const run = useCallback(async () => {
        if (running.current) return;
        running.current = true;
        setBusy(true);
        try {
            await latest.current();
        } catch (error) {
            console.error(error);
        } finally {
            running.current = false;
            setBusy(false);
        }
    }, []);

    return { busy, run };
}
