import { fireEvent, render, screen } from '@testing-library/react';
import '@testing-library/jest-dom';
import { describe, expect, it, vi } from 'vitest';
import { RelaxedLimitsModal } from './RelaxedLimitsModal';

describe('RelaxedLimitsModal', () => {
    it('requires acknowledgement before confirming the run', () => {
        const onConfirm = vi.fn();
        render(<RelaxedLimitsModal onConfirm={onConfirm} onCancel={vi.fn()} />);

        const confirmButton = screen.getByRole('button', { name: 'Confirm and run' });
        expect(confirmButton).toBeDisabled();

        fireEvent.click(screen.getByRole('checkbox'));
        expect(confirmButton).toBeEnabled();

        fireEvent.click(confirmButton);
        expect(onConfirm).toHaveBeenCalledOnce();
    });

    it('can be cancelled without confirming', () => {
        const onCancel = vi.fn();
        const onConfirm = vi.fn();
        render(<RelaxedLimitsModal onConfirm={onConfirm} onCancel={onCancel} />);

        fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));

        expect(onCancel).toHaveBeenCalledOnce();
        expect(onConfirm).not.toHaveBeenCalled();
    });
});
