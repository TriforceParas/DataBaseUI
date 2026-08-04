import type { Connection } from '../types';

/**
 * Production writes are intentionally unlocked only for the current action.
 * This is a UX guardrail; database permissions and the backend read-only policy
 * remain the security boundary.
 */
export const confirmWritableProduction = (connection: Connection): boolean => {
    if (connection.environment !== 'production' || connection.read_only) {
        return true;
    }

    const confirmation = window.prompt(
        `Production writes are enabled for ${connection.name}.\n\nType the connection name to continue:`
    );
    return confirmation === connection.name;
};
