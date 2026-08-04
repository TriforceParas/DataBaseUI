import { describe, expect, it } from 'vitest';
import { type FilterGroup } from '../../types';
import { countEnabledConditions, emptyFilterGroup, filterPredicatePreview } from './filterModel';

const condition = (id: string, column: string, operator: 'equals' | 'between', value: string, value2 = '') => ({
    kind: 'condition' as const,
    value: {
        id,
        enabled: true,
        column,
        operator,
        value,
        value2,
        path: '',
    },
});

describe('filter model', () => {
    it('creates a versioned empty group', () => {
        const group = emptyFilterGroup();

        expect(group).toMatchObject({
            version: 2,
            enabled: true,
            combinator: 'and',
            children: [],
        });
        expect(group.id).toBeTruthy();
    });

    it('counts enabled conditions recursively', () => {
        const group: FilterGroup = {
            ...emptyFilterGroup(),
            children: [
                condition('one', 'name', 'equals', 'Ada'),
                {
                    kind: 'group',
                    value: {
                        ...emptyFilterGroup(),
                        children: [condition('two', 'created_at', 'between', '2026-01-01', '2026-12-31')],
                    },
                },
                {
                    kind: 'condition',
                    value: { ...condition('three', 'disabled', 'equals', 'x').value, enabled: false },
                },
            ],
        };

        expect(countEnabledConditions(group)).toBe(2);
    });

    it('previews placeholders without exposing filter values', () => {
        const group: FilterGroup = {
            ...emptyFilterGroup(),
            children: [
                condition('one', 'email', 'equals', 'secret@example.com'),
                condition('two', 'created_at', 'between', '2026-01-01', '2026-12-31'),
            ],
        };

        const preview = filterPredicatePreview(group);

        expect(preview).toContain('$1');
        expect(preview).toContain('$2');
        expect(preview).toContain('$3');
        expect(preview).not.toContain('secret@example.com');
        expect(preview).not.toContain('2026-01-01');
    });
});
