import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { QueryResults } from './QueryResults';
import { type TabResult } from '../../types/index';

const first = { columns: ['id'], rows: [['1'], ['2']] };
const second = { columns: ['plan', 'total'], rows: [['pro', '3']] };

const renderPanel = (result: TabResult | undefined, overrides: Partial<Parameters<typeof QueryResults>[0]> = {}) =>
    render(
        <QueryResults
            result={result}
            visible
            height={300}
            isResizing={false}
            onToggle={vi.fn()}
            onStartResize={vi.fn()}
            selectedIndices={new Set()}
            setSelectedIndices={vi.fn()}
            onSort={vi.fn()}
            onCopy={vi.fn()}
            onExport={vi.fn()}
            {...overrides}
        />
    );

describe('QueryResults', () => {
    it('shows an empty state before anything has run', () => {
        renderPanel(undefined);
        expect(screen.getByText('Run a query to see its results here.')).toBeInTheDocument();
    });

    it('gives each result set a tab, opens the last one, and copies the set being viewed', () => {
        const onCopy = vi.fn();
        renderPanel(
            { data: second, allData: [first, second], loading: false, error: null, durationMs: 42 },
            { onCopy }
        );
        expect(screen.getByRole('tab', { name: /Result 2/ })).toHaveAttribute('aria-selected', 'true');
        expect(screen.getByText('1 row · 42 ms')).toBeInTheDocument();

        fireEvent.click(screen.getByRole('tab', { name: /Result 1/ }));
        expect(screen.getByText('2 rows · 42 ms')).toBeInTheDocument();
        fireEvent.click(screen.getByRole('button', { name: /Copy/ }));
        fireEvent.click(screen.getByRole('menuitem', { name: 'Copy as CSV' }));
        expect(onCopy).toHaveBeenCalledWith('CSV', first);
    });

    it('switches to Messages and shows the error when a query fails', () => {
        renderPanel({ data: null, loading: false, error: 'relation "nope" does not exist', durationMs: 5 });
        expect(screen.getByRole('tab', { name: /Messages/ })).toHaveAttribute('aria-selected', 'true');
        expect(screen.getByText('relation "nope" does not exist')).toBeInTheDocument();
    });
});
