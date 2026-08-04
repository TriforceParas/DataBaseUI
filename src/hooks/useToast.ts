import { useCallback, useState } from 'react';
import { type ToastMessage } from '../types';

export const useToast = () => {
    const [toasts, setToasts] = useState<ToastMessage[]>([]);

    const addToast = useCallback(
        (title: string, message: string, filePath?: string, type: ToastMessage['type'] = 'success') => {
            const id = crypto.randomUUID();
            setToasts((previous) => [...previous, { id, title, message, filePath, type }]);
            return id;
        },
        []
    );

    const dismissToast = useCallback((id: string) => {
        setToasts((previous) => previous.filter((toast) => toast.id !== id));
    }, []);

    return { toasts, addToast, dismissToast };
};
