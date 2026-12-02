import React, { useEffect, useRef, useState } from 'react';
import styles from '../../styles/MenuButton.module.css';
import menuStyles from '../../styles/Menu.module.css';
import { MenuItem as MenuRow } from './Menu';
import { handleMenuKeyNavigation } from './menuKeyboard';

export interface MenuItem {
    label: React.ReactNode;
    icon?: React.ReactNode;
    /** Destructive action, shown in the error colour. */
    danger?: boolean;
    onSelect: () => void;
    disabled?: boolean;
    /** Marks the current choice (e.g. the active page size). */
    selected?: boolean;
    title?: string;
}

interface MenuButtonProps {
    /** Button content; a chevron is appended. */
    label: React.ReactNode;
    items: MenuItem[];
    /** Class for the trigger button so it matches the surrounding toolbar. */
    buttonClassName?: string;
    align?: 'left' | 'right';
    /** Opens upwards, for menus near the bottom edge. */
    placement?: 'below' | 'above';
    disabled?: boolean;
    title?: string;
    /** Accessible name when the label is icon-only. */
    ariaLabel?: string;
    /** Hide the trailing chevron (e.g. for a "⋯" overflow button). */
    hideChevron?: boolean;
}

const Chevron = () => (
    <svg
        width="12"
        height="12"
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="2"
        aria-hidden="true"
    >
        <path d="m6 9 6 6 6-6" />
    </svg>
);

/**
 * A button that opens a small menu. Owns its open state, closes on outside click, Escape, or
 * selection, and supports arrow-key navigation.
 */
export const MenuButton: React.FC<MenuButtonProps> = ({
    label,
    items,
    buttonClassName,
    align = 'left',
    placement = 'below',
    disabled = false,
    title,
    ariaLabel,
    hideChevron = false,
}) => {
    const [open, setOpen] = useState(false);
    const rootRef = useRef<HTMLDivElement>(null);
    const menuRef = useRef<HTMLDivElement>(null);

    useEffect(() => {
        if (!open) return;
        const onPointerDown = (event: MouseEvent) => {
            if (!rootRef.current?.contains(event.target as Node)) setOpen(false);
        };
        window.addEventListener('mousedown', onPointerDown);
        (
            menuRef.current?.querySelector<HTMLButtonElement>('[aria-checked="true"]:not(:disabled)') ??
            menuRef.current?.querySelector<HTMLButtonElement>('button:not(:disabled)')
        )?.focus();
        return () => window.removeEventListener('mousedown', onPointerDown);
    }, [open]);

    const onMenuKeyDown = (event: React.KeyboardEvent<HTMLDivElement>) => {
        if (event.key === 'Escape') {
            event.preventDefault();
            setOpen(false);
            rootRef.current?.querySelector<HTMLButtonElement>('button')?.focus();
            return;
        }
        handleMenuKeyNavigation(event);
    };

    return (
        <div className={styles.root} ref={rootRef} onClick={(event) => event.stopPropagation()}>
            <button
                type="button"
                className={buttonClassName}
                aria-haspopup="menu"
                aria-expanded={open}
                disabled={disabled}
                title={title}
                aria-label={ariaLabel}
                onClick={(event) => {
                    // Menus inside clickable cards must not trigger the card.
                    event.stopPropagation();
                    setOpen((value) => !value);
                }}
            >
                {label}
                {!hideChevron && <Chevron />}
            </button>
            {open && (
                <div
                    ref={menuRef}
                    role="menu"
                    className={[
                        menuStyles.panel,
                        styles.menu,
                        align === 'right' ? styles.alignRight : '',
                        placement === 'above' ? styles.above : '',
                    ].join(' ')}
                    onKeyDown={onMenuKeyDown}
                >
                    {items.map((item, index) => (
                        <MenuRow
                            key={index}
                            icon={item.icon}
                            danger={item.danger}
                            selected={item.selected}
                            disabled={item.disabled}
                            title={item.title}
                            onSelect={() => {
                                setOpen(false);
                                item.onSelect();
                            }}
                        >
                            {item.label}
                        </MenuRow>
                    ))}
                </div>
            )}
        </div>
    );
};
