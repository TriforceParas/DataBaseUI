import React, { useEffect, useRef, useState, useSyncExternalStore } from 'react';
import styles from '../../styles/Dialogs.module.css';
import { settle, snapshot, subscribe, type DialogRequest } from './dialogService';

/** Renders the queued in-app dialogs (one at a time). Mount once per window. */
export const DialogHost: React.FC = () => {
    const request = useSyncExternalStore(subscribe, snapshot, snapshot);
    if (!request) return null;
    return <DialogView key={request.id} request={request} />;
};

const DialogView: React.FC<{ request: DialogRequest }> = ({ request }) => {
    const { options, kind } = request;
    const [typed, setTyped] = useState('');
    const cancelRef = useRef<HTMLButtonElement>(null);
    const confirmRef = useRef<HTMLButtonElement>(null);
    const inputRef = useRef<HTMLInputElement>(null);
    const titleId = `dialog-title-${request.id}`;

    const close = (result: boolean) => {
        settle(request.id);
        if (request.kind === 'alert') request.resolve();
        else request.resolve(result);
    };

    useEffect(() => {
        if (kind === 'typed') inputRef.current?.focus();
        else if (options.danger && kind === 'confirm') cancelRef.current?.focus();
        else confirmRef.current?.focus();
    }, [kind, options.danger]);

    const canConfirm = request.kind !== 'typed' || typed === request.options.expected;
    const confirmLabel = options.confirmLabel ?? (kind === 'alert' ? 'OK' : kind === 'typed' ? 'Continue' : 'Confirm');

    return (
        <div className={styles.backdrop}>
            <div
                className={styles.dialog}
                role={kind === 'alert' ? 'alertdialog' : 'dialog'}
                aria-modal="true"
                aria-labelledby={titleId}
                onKeyDown={(event) => {
                    if (event.key === 'Escape') {
                        event.preventDefault();
                        close(false);
                    }
                }}
            >
                <div className={styles.header}>
                    <span className={`${styles.icon} ${options.danger ? styles.iconDanger : ''}`} aria-hidden="true">
                        !
                    </span>
                    <h2 id={titleId}>{options.title}</h2>
                </div>
                <div className={styles.body}>
                    {options.message !== '' && <div className={styles.message}>{options.message}</div>}
                    {request.kind === 'typed' && (
                        <label className={styles.typed}>
                            <span>
                                Type <code>{request.options.expected}</code> to continue
                            </span>
                            <input
                                ref={inputRef}
                                aria-label={`Type ${request.options.expected} to continue`}
                                value={typed}
                                spellCheck={false}
                                autoComplete="off"
                                onChange={(event) => setTyped(event.target.value)}
                                onKeyDown={(event) => {
                                    if (event.key === 'Enter' && canConfirm) close(true);
                                }}
                            />
                        </label>
                    )}
                </div>
                <div className={styles.actions}>
                    {kind !== 'alert' && (
                        <button ref={cancelRef} type="button" className={styles.cancel} onClick={() => close(false)}>
                            {options.cancelLabel ?? 'Cancel'}
                        </button>
                    )}
                    <button
                        ref={confirmRef}
                        type="button"
                        className={`${styles.confirm} ${options.danger ? styles.confirmDanger : ''}`}
                        disabled={!canConfirm}
                        onClick={() => close(true)}
                    >
                        {confirmLabel}
                    </button>
                </div>
            </div>
        </div>
    );
};
