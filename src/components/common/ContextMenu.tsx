import React, { useEffect, useLayoutEffect, useRef, useState } from 'react';
import menuStyles from '../../styles/Menu.module.css';
import { handleMenuKeyNavigation } from './menuKeyboard';
import { Portal } from './Portal';

interface ContextMenuProps {
    x: number;
    y: number;
    onClose: () => void;
    /** MenuItem / MenuSeparator elements. */
    children: React.ReactNode;
    'aria-label'?: string;
}

/**
 * Right-click menu at the pointer. Stays inside the window, closes on outside click, Escape, or
 * a second right-click, and supports arrow-key navigation. Items close it by calling onClose.
 */
export const ContextMenu: React.FC<ContextMenuProps> = ({ x, y, onClose, children, 'aria-label': ariaLabel }) => {
    const menuRef = useRef<HTMLDivElement>(null);
    const [position, setPosition] = useState({ top: y, left: x });

    useLayoutEffect(() => {
        const menu = menuRef.current;
        if (!menu) return;
        const { width, height } = menu.getBoundingClientRect();
        const margin = 6;
        setPosition({
            top: Math.max(margin, y + height > window.innerHeight - margin ? y - height : y),
            left: Math.max(margin, x + width > window.innerWidth - margin ? x - width : x),
        });
    }, [x, y, children]);

    useEffect(() => {
        menuRef.current?.querySelector<HTMLButtonElement>('[role^="menuitem"]:not(:disabled)')?.focus();
    }, []);

    return (
        <Portal>
            <div
                style={{ position: 'fixed', inset: 0, zIndex: 9998 }}
                onClick={(e) => {
                    e.stopPropagation();
                    onClose();
                }}
                onContextMenu={(e) => {
                    e.preventDefault();
                    onClose();
                }}
            />
            <div
                ref={menuRef}
                role="menu"
                aria-label={ariaLabel}
                className={menuStyles.panel}
                data-context-menu="true"
                style={{ position: 'fixed', top: position.top, left: position.left, zIndex: 9999 }}
                onClick={(e) => e.stopPropagation()}
                onKeyDown={(e) => {
                    if (e.key === 'Escape') {
                        e.preventDefault();
                        onClose();
                    } else {
                        handleMenuKeyNavigation(e);
                    }
                }}
            >
                {children}
            </div>
        </Portal>
    );
};
