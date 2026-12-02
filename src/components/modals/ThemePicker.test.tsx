import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { ThemePicker } from './ThemePicker';

const themes = [
    { id: 'purple-dusk', name: 'Purple Dusk', type: 'dark' },
    { id: 'purple-dusk-light', name: 'Purple Dusk (Light)', type: 'light' },
    { id: 'amoled', name: 'Amoled', type: 'dark' },
    { id: 'warm-sepia', name: 'Warm / Sepia', type: 'light' },
];

describe('ThemePicker', () => {
    it('shows only the themes available in the current mode and marks the active one', () => {
        render(<ThemePicker theme="purple-dusk-light" setTheme={vi.fn()} availableThemes={themes} />);
        const picker = screen.getByRole('radiogroup', { name: 'Theme' });
        expect(picker).toHaveTextContent('Purple Dusk');
        expect(picker).toHaveTextContent('Warm / Sepia');
        expect(picker).not.toHaveTextContent('Amoled');
        expect(screen.getByRole('radio', { name: 'Purple Dusk' })).toHaveAttribute('aria-checked', 'true');
    });

    it('switches the active family to its other variant when the mode changes', () => {
        const setTheme = vi.fn();
        render(<ThemePicker theme="purple-dusk-light" setTheme={setTheme} availableThemes={themes} />);
        fireEvent.click(screen.getByRole('radio', { name: 'Dark' }));
        expect(setTheme).toHaveBeenCalledWith('purple-dusk');
        expect(screen.getByRole('radiogroup', { name: 'Theme' })).toHaveTextContent('Amoled');
    });

    it('applies the chosen variant for the current mode', () => {
        const setTheme = vi.fn();
        render(<ThemePicker theme="purple-dusk-light" setTheme={setTheme} availableThemes={themes} />);
        fireEvent.click(screen.getByRole('radio', { name: 'Warm / Sepia' }));
        expect(setTheme).toHaveBeenCalledWith('warm-sepia');
    });
});
