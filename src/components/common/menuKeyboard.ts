import type React from 'react';

const ITEM_SELECTOR = '[role^="menuitem"]:not(:disabled)';

/**
 * Arrow-key / Home / End navigation between the enabled items of a `role="menu"` container.
 * Attach to the menu's onKeyDown; Escape handling is left to the caller.
 */
export function handleMenuKeyNavigation(event: React.KeyboardEvent<HTMLElement>): void {
    const container = event.currentTarget;
    const items = Array.from(container.querySelectorAll<HTMLElement>(ITEM_SELECTOR));
    if (items.length === 0) return;

    const current = items.indexOf(document.activeElement as HTMLElement);
    let next: number;
    switch (event.key) {
        case 'ArrowDown':
            next = current < 0 ? 0 : (current + 1) % items.length;
            break;
        case 'ArrowUp':
            next = current < 0 ? items.length - 1 : (current - 1 + items.length) % items.length;
            break;
        case 'Home':
            next = 0;
            break;
        case 'End':
            next = items.length - 1;
            break;
        default:
            return;
    }
    event.preventDefault();
    items[next].focus();
}
