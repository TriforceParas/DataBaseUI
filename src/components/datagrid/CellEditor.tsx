import React, { useLayoutEffect, useRef, useState } from 'react';
import ReactDOM from 'react-dom';
import styles from '../../styles/DataGrid.module.css';

interface CellEditorProps {
    /** The grid cell being edited; the editor opens over it. */
    anchor: React.RefObject<HTMLElement | null>;
    value: string;
    onChange: (value: string) => void;
    onSave: () => void;
    onCancel: () => void;
}

const MARGIN = 8;
const FOOTER_HEIGHT = 28;
const MIN_WIDTH = 280;
const MIN_TEXT_HEIGHT = 96;

interface Box {
    left: number;
    top: number;
    width: number;
    height: number;
}

/** Two columns wide and three rows tall, nudged so it never leaves the window. */
const measure = (cell: HTMLElement): Box => {
    const rect = cell.getBoundingClientRect();
    const width = Math.min(Math.max(rect.width * 2, MIN_WIDTH), window.innerWidth - MARGIN * 2);
    const height = Math.min(
        Math.max(rect.height * 3, MIN_TEXT_HEIGHT),
        window.innerHeight - MARGIN * 2 - FOOTER_HEIGHT
    );
    const left = Math.max(MARGIN, Math.min(rect.left, window.innerWidth - MARGIN - width));
    const top = Math.max(MARGIN, Math.min(rect.top, window.innerHeight - MARGIN - height - FOOTER_HEIGHT));
    return { left, top, width, height };
};

/**
 * Floating editor for one grid cell. It is rendered outside the table so the row keeps its
 * height while editing, and it shows long or multi-line values without cramping them.
 */
export const CellEditor: React.FC<CellEditorProps> = ({ anchor, value, onChange, onSave, onCancel }) => {
    const textareaRef = useRef<HTMLTextAreaElement>(null);
    const finished = useRef(false);
    const [box, setBox] = useState<Box | null>(null);

    useLayoutEffect(() => {
        const update = () => anchor.current && setBox(measure(anchor.current));
        update();
        // Capture scrolls from any ancestor (the grid scrolls inside the page).
        window.addEventListener('scroll', update, true);
        window.addEventListener('resize', update);
        return () => {
            window.removeEventListener('scroll', update, true);
            window.removeEventListener('resize', update);
        };
    }, [anchor]);

    useLayoutEffect(() => {
        const textarea = textareaRef.current;
        if (!textarea || !box) return;
        textarea.focus({ preventScroll: true });
        // Only on first appearance: start typing at the end of the existing value.
        textarea.setSelectionRange(textarea.value.length, textarea.value.length);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [box === null]);

    // Save or cancel exactly once. Unmounting a focused textarea can also fire blur.
    const finish = (action: () => void) => {
        if (finished.current) return;
        finished.current = true;
        action();
    };

    const handleKeyDown = (e: React.KeyboardEvent) => {
        // Nothing typed here should reach the grid's own shortcuts (copy, arrows, delete…).
        e.stopPropagation();
        if (e.nativeEvent.isComposing) return;
        if (e.key === 'Escape') {
            e.preventDefault();
            finish(onCancel);
        } else if (e.key === 'Enter' && (!e.shiftKey || e.ctrlKey || e.metaKey)) {
            e.preventDefault();
            finish(onSave);
        }
    };

    if (!box) return null;

    const lines = value.split('\n').length;

    return ReactDOM.createPortal(
        <div
            className={styles.cellEditor}
            style={{ left: box.left, top: box.top, width: box.width }}
            // Events from a portal still bubble through React to the cell; keep them out of its selection logic.
            onMouseDown={(e) => {
                e.stopPropagation();
                if (e.target !== textareaRef.current) e.preventDefault();
            }}
            onMouseUp={(e) => e.stopPropagation()}
            onMouseEnter={(e) => e.stopPropagation()}
            onClick={(e) => e.stopPropagation()}
            onDoubleClick={(e) => e.stopPropagation()}
            onContextMenu={(e) => e.stopPropagation()}
        >
            <textarea
                ref={textareaRef}
                className={styles.cellEditorInput}
                style={{ height: box.height }}
                value={value}
                spellCheck={false}
                aria-label="Edit cell value"
                onChange={(e) => onChange(e.target.value)}
                onKeyDown={handleKeyDown}
                onBlur={() => finish(onSave)}
            />
            <div className={styles.cellEditorFooter}>
                <span className={styles.cellEditorHints}>
                    <span>
                        <kbd>Enter</kbd> save
                    </span>
                    <span>
                        <kbd>Shift</kbd>
                        <kbd>Enter</kbd> new line
                    </span>
                    <span>
                        <kbd>Esc</kbd> cancel
                    </span>
                </span>
                <span className={styles.cellEditorCount}>
                    {lines > 1 && `${lines} lines · `}
                    {value.length.toLocaleString()} chars
                </span>
            </div>
        </div>,
        document.body
    );
};
