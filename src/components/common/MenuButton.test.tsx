import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { MenuButton } from './MenuButton';

const renderMenu = (onCsv = vi.fn()) =>
    render(
        <div>
            <MenuButton
                label="Export"
                items={[
                    { label: 'As CSV', onSelect: onCsv },
                    { label: 'As JSON', onSelect: vi.fn(), disabled: true },
                ]}
            />
            <p>outside</p>
        </div>
    );

describe('MenuButton', () => {
    it('opens, runs the chosen item, and closes', () => {
        const onCsv = vi.fn();
        renderMenu(onCsv);
        fireEvent.click(screen.getByRole('button', { name: 'Export' }));
        expect(screen.getByRole('menuitem', { name: 'As JSON' })).toBeDisabled();
        fireEvent.click(screen.getByRole('menuitem', { name: 'As CSV' }));
        expect(onCsv).toHaveBeenCalledOnce();
        expect(screen.queryByRole('menu')).toBeNull();
    });

    it('closes on an outside click and on Escape', () => {
        renderMenu();
        fireEvent.click(screen.getByRole('button', { name: 'Export' }));
        fireEvent.mouseDown(screen.getByText('outside'));
        expect(screen.queryByRole('menu')).toBeNull();

        fireEvent.click(screen.getByRole('button', { name: 'Export' }));
        fireEvent.keyDown(screen.getByRole('menu'), { key: 'Escape' });
        expect(screen.queryByRole('menu')).toBeNull();
    });
});
