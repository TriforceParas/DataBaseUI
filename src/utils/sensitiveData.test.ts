import { describe, expect, it } from 'vitest';
import { findSensitiveColumns } from './sensitiveData';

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
