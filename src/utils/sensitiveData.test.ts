import { describe, expect, it, vi } from 'vitest';
import { findSensitiveColumns, writeProtectedClipboard } from './sensitiveData';

describe('sensitive data detection', () => {
    it('finds credential, identity, payment, and contact columns', () => {
        expect(
            findSensitiveColumns(['id', 'password_hash', 'api_token', 'social_security_number', 'card_number', 'email'])
        ).toEqual(['password_hash', 'api_token', 'social_security_number', 'card_number', 'email']);
    });

    it('does not flag ordinary similarly named columns', () => {
        expect(findSensitiveColumns(['id', 'tokenizer_count', 'secretary_name', 'updated_at'])).toEqual([]);
    });
});

describe('protected clipboard', () => {
    it('waits for an asynchronous refusal and does not copy sensitive columns', async () => {
        const writeText = vi.fn().mockResolvedValue(undefined);
        Object.assign(navigator, { clipboard: { writeText, readText: vi.fn() } });

        const copied = await writeProtectedClipboard('secret', ['password'], async () => false);

        expect(copied).toBe(false);
        expect(writeText).not.toHaveBeenCalled();
    });

    it('copies ordinary columns without asking', async () => {
        const writeText = vi.fn().mockResolvedValue(undefined);
        Object.assign(navigator, { clipboard: { writeText, readText: vi.fn() } });
        const ask = vi.fn();

        expect(await writeProtectedClipboard('42', ['id'], ask)).toBe(true);
        expect(ask).not.toHaveBeenCalled();
        expect(writeText).toHaveBeenCalledWith('42');
    });
});
