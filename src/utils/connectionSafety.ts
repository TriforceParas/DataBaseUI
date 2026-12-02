import type { Connection } from '../types';
import { typedConfirmDialog } from '../components/common/dialogService';

/**
 * Production writes are intentionally unlocked only for the current action.
 * This is a UX guardrail; database permissions and the backend read-only policy
 * remain the security boundary.
 */
export const confirmWritableProduction = async (connection: Connection): Promise<boolean> => {
    if (connection.environment !== 'production' || connection.read_only) {
        return true;
    }

    return typedConfirmDialog({
        title: 'Open a writable production connection?',
        message: `Production writes are enabled for ${connection.name}. Changes you make will affect live data.`,
        expected: connection.name,
        confirmLabel: 'Open connection',
        danger: true,
    });
};
