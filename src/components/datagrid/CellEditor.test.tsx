import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { CellEditor } from './CellEditor';

const setup = (value = 'hello') => {
    const cell = document.createElement('td');
    cell.getBoundingClientRect = () => ({ left: 100, top: 100, width: 120, height: 32 }) as DOMRect;
    document.body.appendChild(cell);
    const onSave = vi.fn();
    const onCancel = vi.fn();
    const onChange = vi.fn();
    render(
        <CellEditor anchor={{ current: cell }} value={value} onChange={onChange} onSave={onSave} onCancel={onCancel} />
    );
    return { textarea: screen.getByRole('textbox', { name: 'Edit cell value' }), onSave, onCancel, onChange };
};

describe('CellEditor', () => {
    it('is wider and taller than the cell it edits and shows a character count', () => {
        const { textarea } = setup('abc\ndef');
        expect(parseInt(textarea.parentElement!.style.width)).toBeGreaterThanOrEqual(240);
        expect(parseInt(textarea.style.height)).toBeGreaterThanOrEqual(96);
        expect(screen.getByText('2 lines · 7 chars')).toBeInTheDocument();
    });

    it('saves on Enter, keeps Shift+Enter for new lines, and saves only once on the following blur', () => {
        const { textarea, onSave } = setup();
        fireEvent.keyDown(textarea, { key: 'Enter', shiftKey: true });
        expect(onSave).not.toHaveBeenCalled();
        fireEvent.keyDown(textarea, { key: 'Enter' });
        fireEvent.blur(textarea);
        expect(onSave).toHaveBeenCalledTimes(1);
    });

    it('cancels on Escape without saving when focus is then lost', () => {
        const { textarea, onSave, onCancel } = setup();
        fireEvent.keyDown(textarea, { key: 'Escape' });
        fireEvent.blur(textarea);
        expect(onCancel).toHaveBeenCalledTimes(1);
        expect(onSave).not.toHaveBeenCalled();
    });
});
