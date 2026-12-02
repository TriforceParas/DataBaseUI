import { act, fireEvent, render, renderHook } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { useBusyAction } from '../../hooks/useBusyAction';
import { RefreshIcon } from './RefreshIcon';

describe('useBusyAction', () => {
    it('is busy until the action settles and ignores repeat triggers meanwhile', async () => {
        let finish!: () => void;
        const action = vi.fn(() => new Promise<void>((resolve) => (finish = resolve)));
        const { result } = renderHook(() => useBusyAction(action));

        let first!: Promise<void>;
        act(() => {
            first = result.current.run();
            void result.current.run();
        });
        expect(result.current.busy).toBe(true);
        expect(action).toHaveBeenCalledOnce();

        await act(async () => {
            finish();
            await first;
        });
        expect(result.current.busy).toBe(false);
    });

    it('recovers from a failing action', async () => {
        vi.spyOn(console, 'error').mockImplementation(() => {});
        const { result } = renderHook(() => useBusyAction(() => Promise.reject(new Error('offline'))));
        await act(() => result.current.run());
        expect(result.current.busy).toBe(false);
    });
});

describe('RefreshIcon', () => {
    it('keeps turning after the refresh finishes until the current rotation completes', () => {
        const { container, rerender } = render(<RefreshIcon spinning />);
        const icon = container.firstElementChild!;
        expect(icon.className).toMatch(/spin/);

        rerender(<RefreshIcon spinning={false} />);
        expect(icon.className).toMatch(/spin/);

        // jsdom lacks CSS animations, so React listens for the webkit-prefixed name there.
        fireEvent.animationIteration(icon);
        fireEvent(icon, new Event('webkitAnimationIteration', { bubbles: true }));
        expect(icon.className).not.toMatch(/spin/);
    });
});
