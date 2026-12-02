import React, { useState } from 'react';
import { RiErrorWarningLine } from 'react-icons/ri';
import styles from '../../styles/Form.module.css';
import { BaseModal } from './BaseModal';

interface RelaxedLimitsModalProps {
    onConfirm: () => void;
    onCancel: () => void;
}

export const RelaxedLimitsModal: React.FC<RelaxedLimitsModalProps> = ({ onConfirm, onCancel }) => {
    const [acknowledged, setAcknowledged] = useState(false);

    return (
        <BaseModal
            title="Run with relaxed limits?"
            icon={<RiErrorWarningLine size={24} color="#d97706" />}
            onClose={onCancel}
        >
            <p
                style={{
                    color: 'var(--text-secondary)',
                    fontSize: '0.9rem',
                    lineHeight: 1.55,
                    margin: '0 0 1rem',
                }}
            >
                This query can use significantly more database time and application memory. The relaxed budget applies
                only to this run and still has these hard limits:
            </p>

            <ul
                style={{
                    color: 'var(--text-primary)',
                    fontSize: '0.9rem',
                    lineHeight: 1.7,
                    margin: '0 0 1rem',
                    paddingLeft: '1.4rem',
                }}
            >
                <li>15-minute timeout</li>
                <li>100,000 result rows</li>
                <li>100 MiB result size</li>
            </ul>

            <label
                style={{
                    display: 'flex',
                    alignItems: 'flex-start',
                    gap: '0.65rem',
                    padding: '0.75rem',
                    border: '1px solid var(--border-color)',
                    borderRadius: 'var(--radius-sm)',
                    color: 'var(--text-primary)',
                    cursor: 'pointer',
                    fontSize: '0.86rem',
                    lineHeight: 1.45,
                }}
            >
                <input
                    type="checkbox"
                    checked={acknowledged}
                    onChange={(event) => setAcknowledged(event.target.checked)}
                    style={{ marginTop: 2, accentColor: 'var(--accent-primary)' }}
                />
                <span>I understand that this query may put additional load on the database and this application.</span>
            </label>

            <div style={{ display: 'flex', justifyContent: 'flex-end', gap: '0.75rem', marginTop: '1.5rem' }}>
                <button
                    type="button"
                    onClick={onCancel}
                    style={{
                        padding: '0.5rem 1rem',
                        background: 'transparent',
                        border: '1px solid var(--border-color)',
                        borderRadius: 'var(--radius-sm)',
                        color: 'var(--text-primary)',
                        cursor: 'pointer',
                        fontSize: '0.9rem',
                        height: 36,
                    }}
                >
                    Cancel
                </button>
                <button
                    type="button"
                    onClick={onConfirm}
                    disabled={!acknowledged}
                    className={styles.addButton}
                    style={{
                        flex: 'none',
                        backgroundColor: '#d97706',
                        padding: '0.5rem 1rem',
                        opacity: acknowledged ? 1 : 0.45,
                        cursor: acknowledged ? 'pointer' : 'not-allowed',
                    }}
                >
                    Confirm and run
                </button>
            </div>
        </BaseModal>
    );
};
