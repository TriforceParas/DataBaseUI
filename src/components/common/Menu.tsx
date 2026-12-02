import React from 'react';
import styles from '../../styles/Menu.module.css';

interface MenuItemProps {
    icon?: React.ReactNode;
    /** Trailing hint text, e.g. a keyboard shortcut or a badge. */
    hint?: React.ReactNode;
    /** Destructive action, shown in the error colour. */
    danger?: boolean;
    /** Marks the current choice. When set (true or false) the item is a radio menu item. */
    selected?: boolean;
    disabled?: boolean;
    title?: string;
    onSelect: () => void;
    children: React.ReactNode;
}

/** A single row inside a menu panel (`Menu.module.css` `.panel`). */
export const MenuItem: React.FC<MenuItemProps> = ({
    icon,
    hint,
    danger = false,
    selected,
    disabled = false,
    title,
    onSelect,
    children,
}) => {
    const isRadio = selected !== undefined;
    return (
        <button
            type="button"
            role={isRadio ? 'menuitemradio' : 'menuitem'}
            aria-checked={isRadio ? selected : undefined}
            tabIndex={-1}
            disabled={disabled}
            title={title}
            className={[styles.item, danger ? styles.danger : '', selected ? styles.selected : '']
                .filter(Boolean)
                .join(' ')}
            onClick={(event) => {
                event.stopPropagation();
                if (!disabled) onSelect();
            }}
        >
            <span className={styles.icon} aria-hidden="true">
                {icon}
            </span>
            <span className={styles.label}>{children}</span>
            {hint !== undefined && <span className={styles.hint}>{hint}</span>}
            {selected && (
                <svg
                    className={styles.check}
                    width="14"
                    height="14"
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="2.5"
                    aria-hidden="true"
                >
                    <path d="M20 6 9 17l-5-5" />
                </svg>
            )}
        </button>
    );
};

export const MenuSeparator: React.FC = () => <div role="separator" className={styles.separator} />;
