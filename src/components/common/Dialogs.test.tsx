import { act, fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { DialogHost } from './Dialogs';
import { alertDialog, confirmDialog, typedConfirmDialog } from './dialogService';

describe('in-app dialogs', () => {
    it('resolves confirm with false on Cancel and true on confirm', async () => {
        render(<DialogHost />);

        let pending!: Promise<boolean>;
        act(() => {
            pending = confirmDialog({ title: 'Delete key?', message: 'Gone for good.', confirmLabel: 'Delete' });
        });
        fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
        await expect(pending).resolves.toBe(false);

        act(() => {
            pending = confirmDialog({ title: 'Delete key?', message: 'Gone for good.', confirmLabel: 'Delete' });
        });
        fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
        await expect(pending).resolves.toBe(true);
        expect(screen.queryByRole('dialog')).toBeNull();
    });

    it('treats Escape as cancel', async () => {
        render(<DialogHost />);
        let pending!: Promise<boolean>;
        act(() => {
            pending = confirmDialog({ title: 'Continue?', message: '' });
        });
        fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' });
        await expect(pending).resolves.toBe(false);
    });

    it('only enables a typed confirmation once the exact phrase is entered', async () => {
        render(<DialogHost />);
        let pending!: Promise<boolean>;
        act(() => {
            pending = typedConfirmDialog({ title: 'Production', message: 'Live data', expected: 'prod-db' });
        });
        const confirm = screen.getByRole('button', { name: 'Continue' });
        const input = screen.getByRole('textbox', { name: 'Type prod-db to continue' });

        fireEvent.change(input, { target: { value: 'prod' } });
        expect(confirm).toBeDisabled();
        fireEvent.change(input, { target: { value: 'prod-db' } });
        expect(confirm).toBeEnabled();
        fireEvent.click(confirm);
        await expect(pending).resolves.toBe(true);
    });

    it('shows queued dialogs one at a time', async () => {
        render(<DialogHost />);
        let first!: Promise<void>;
        act(() => {
            first = alertDialog({ title: 'First', message: '' });
            void alertDialog({ title: 'Second', message: '' });
        });
        expect(screen.getByRole('alertdialog', { name: 'First' })).toBeInTheDocument();
        fireEvent.click(screen.getByRole('button', { name: 'OK' }));
        await first;
        expect(screen.getByRole('alertdialog', { name: 'Second' })).toBeInTheDocument();
        fireEvent.click(screen.getByRole('button', { name: 'OK' }));
    });

    it('focuses Cancel first for destructive confirmations', async () => {
        render(<DialogHost />);
        let pending!: Promise<boolean>;
        act(() => {
            pending = confirmDialog({ title: 'Delete?', message: '', confirmLabel: 'Delete', danger: true });
        });
        expect(screen.getByRole('button', { name: 'Cancel' })).toHaveFocus();
        fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
        await expect(pending).resolves.toBe(false);
    });
});
