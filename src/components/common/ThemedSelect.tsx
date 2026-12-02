import React, { useCallback, useEffect, useId, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import styles from '../../styles/ThemedSelect.module.css';

export interface ThemedSelectOption {
    value: string;
    label: string;
    disabled?: boolean;
}

interface ThemedSelectProps {
    value: string;
    options: ThemedSelectOption[];
    onChange: (value: string) => void;
    ariaLabel: string;
    disabled?: boolean;
    compact?: boolean;
}

export const ThemedSelect = ({
    value,
    options,
    onChange,
    ariaLabel,
    disabled = false,
    compact = false,
}: ThemedSelectProps) => {
    const triggerRef = useRef<HTMLButtonElement>(null);
    const menuRef = useRef<HTMLDivElement>(null);
    const listboxId = `themed-select-${useId().replace(/:/g, '')}`;
    const [open, setOpen] = useState(false);
    const [activeIndex, setActiveIndex] = useState(0);
    const [menuStyle, setMenuStyle] = useState<React.CSSProperties>({});
    const selectedIndex = options.findIndex((option) => option.value === value);
    const selectedOption = options[selectedIndex] ?? options[0];

    const updateMenuPosition = useCallback(() => {
        const trigger = triggerRef.current;
        if (!trigger) return;
        const rect = trigger.getBoundingClientRect();
        const viewportPadding = 8;
        const optionHeight = compact ? 34 : 42;
        const estimatedHeight = Math.min(260, options.length * optionHeight + 10);
        const spaceBelow = window.innerHeight - rect.bottom - viewportPadding;
        const openAbove = spaceBelow < estimatedHeight && rect.top > spaceBelow;
        const top = openAbove
            ? Math.max(viewportPadding, rect.top - estimatedHeight - 4)
            : Math.min(rect.bottom + 4, window.innerHeight - viewportPadding);
        const width = Math.min(rect.width, window.innerWidth - viewportPadding * 2);
        const left = Math.min(
            Math.max(viewportPadding, rect.left),
            Math.max(viewportPadding, window.innerWidth - width - viewportPadding)
        );
        setMenuStyle({ top, left, width, maxHeight: estimatedHeight });
    }, [compact, options.length]);

    useEffect(() => {
        if (!open) return;
        updateMenuPosition();
        const handleOutsidePointer = (event: PointerEvent) => {
            const target = event.target as Node;
            if (!triggerRef.current?.contains(target) && !menuRef.current?.contains(target)) setOpen(false);
        };
        const handleLayoutChange = () => updateMenuPosition();
        document.addEventListener('pointerdown', handleOutsidePointer);
        window.addEventListener('resize', handleLayoutChange);
        window.addEventListener('scroll', handleLayoutChange, true);
        return () => {
            document.removeEventListener('pointerdown', handleOutsidePointer);
            window.removeEventListener('resize', handleLayoutChange);
            window.removeEventListener('scroll', handleLayoutChange, true);
        };
    }, [open, updateMenuPosition]);

    useEffect(() => {
        if (open) setActiveIndex(Math.max(0, selectedIndex));
    }, [open, selectedIndex]);

    const moveActive = (direction: 1 | -1) => {
        if (options.length === 0) return;
        let next = activeIndex;
        for (let attempts = 0; attempts < options.length; attempts += 1) {
            next = (next + direction + options.length) % options.length;
            if (!options[next]?.disabled) {
                setActiveIndex(next);
                return;
            }
        }
    };

    const selectOption = (option: ThemedSelectOption) => {
        if (option.disabled) return;
        onChange(option.value);
        setOpen(false);
        triggerRef.current?.focus();
    };

    const menu = open
        ? createPortal(
              <div
                  ref={menuRef}
                  id={listboxId}
                  className={styles.selectMenu}
                  style={menuStyle}
                  role="listbox"
                  aria-label={`${ariaLabel} options`}
              >
                  {options.map((option, index) => {
                      const selected = option.value === value;
                      return (
                          <button
                              key={option.value}
                              type="button"
                              role="option"
                              aria-selected={selected}
                              disabled={option.disabled}
                              className={`${styles.selectOption} ${compact ? styles.selectOptionCompact : ''} ${index === activeIndex ? styles.selectOptionActive : ''} ${selected ? styles.selectOptionSelected : ''}`}
                              onMouseEnter={() => setActiveIndex(index)}
                              onClick={() => selectOption(option)}
                          >
                              <span className={styles.selectOptionLabel}>{option.label}</span>
                              {selected && <span className={styles.selectOptionCheck}>✓</span>}
                          </button>
                      );
                  })}
              </div>,
              document.body
          )
        : null;

    return (
        <div className={styles.selectRoot}>
            <button
                ref={triggerRef}
                type="button"
                role="combobox"
                aria-label={ariaLabel}
                aria-expanded={open}
                aria-haspopup="listbox"
                aria-controls={listboxId}
                disabled={disabled}
                className={`${styles.selectTrigger} ${compact ? styles.selectTriggerCompact : ''} ${disabled ? styles.selectTriggerDisabled : ''}`}
                onClick={() => {
                    if (!disabled) setOpen((current) => !current);
                }}
                onKeyDown={(event) => {
                    if (disabled) return;
                    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
                        event.preventDefault();
                        if (!open) setOpen(true);
                        else moveActive(event.key === 'ArrowDown' ? 1 : -1);
                    } else if (event.key === 'Enter' || event.key === ' ') {
                        event.preventDefault();
                        if (open && options[activeIndex]) selectOption(options[activeIndex]);
                        else setOpen(true);
                    } else if (event.key === 'Escape') {
                        setOpen(false);
                    } else if (event.key === 'Tab') {
                        setOpen(false);
                    }
                }}
            >
                <span className={styles.selectValue}>{selectedOption?.label ?? 'Select an option'}</span>
                <span className={`${styles.selectChevron} ${open ? styles.selectChevronOpen : ''}`} aria-hidden="true">
                    ▾
                </span>
            </button>
            {menu}
        </div>
    );
};
