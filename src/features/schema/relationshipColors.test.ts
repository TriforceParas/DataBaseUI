import { describe, expect, it } from 'vitest';
import { buildReferencedKeyColorMap } from './relationshipColors';

describe('schema relationship colors', () => {
    it('assigns one shared color per referenced key and unique colors to different keys', () => {
        const colors = buildReferencedKeyColorMap(['users.id', 'users.id', 'teams.id', 'accounts.account_id']);

        expect(colors.size).toBe(3);
        expect(colors.get('users.id')).toBeDefined();
        expect(new Set(colors.values()).size).toBe(colors.size);
    });

    it('is deterministic regardless of relationship discovery order or casing', () => {
        const first = buildReferencedKeyColorMap(['users.id', 'teams.id']);
        const second = buildReferencedKeyColorMap(['TEAMS.ID', 'USERS.ID']);

        expect(Array.from(second.entries())).toEqual(Array.from(first.entries()));
    });
});
