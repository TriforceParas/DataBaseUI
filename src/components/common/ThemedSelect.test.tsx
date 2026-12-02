import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { ThemedSelect } from './ThemedSelect';

describe('ThemedSelect', () => {
    it('opens a themed listbox and selects an option', () => {
        const onChange = vi.fn();
        render(
            <ThemedSelect
                value=""
                ariaLabel="Default value"
                compact
                options={[
                    { value: '', label: 'None' },
                    { value: 'TRUE', label: 'TRUE' },
                ]}
                onChange={onChange}
            />
        );

        fireEvent.click(screen.getByRole('combobox', { name: 'Default value' }));
        expect(screen.getByRole('listbox', { name: 'Default value options' })).toBeInTheDocument();

        fireEvent.click(screen.getByRole('option', { name: 'TRUE' }));
        expect(onChange).toHaveBeenCalledWith('TRUE');
        expect(screen.queryByRole('listbox')).not.toBeInTheDocument();
    });
});
