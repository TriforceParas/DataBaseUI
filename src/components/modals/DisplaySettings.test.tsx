import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { DisplaySettings } from './DisplaySettings';

describe('DisplaySettings', () => {
    it('steps the scale and clamps to the keyboard-shortcut limits', () => {
        const setZoom = vi.fn();
        const { rerender } = render(<DisplaySettings zoom={1.2} setZoom={setZoom} />);
        fireEvent.click(screen.getByRole('button', { name: 'Increase scale' }));
        expect(setZoom).toHaveBeenLastCalledWith(1.3);

        rerender(<DisplaySettings zoom={2} setZoom={setZoom} />);
        expect(screen.getByRole('button', { name: 'Increase scale' })).toBeDisabled();
    });

    it('applies presets and highlights the active one', () => {
        const setZoom = vi.fn();
        render(<DisplaySettings zoom={1} setZoom={setZoom} />);
        expect(screen.getByRole('button', { name: '100% · Default' }).className).toMatch(/presetActive/);
        fireEvent.click(screen.getByRole('button', { name: '125%' }));
        expect(setZoom).toHaveBeenCalledWith(1.25);
    });
});
