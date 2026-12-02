import { type ReactNode } from 'react';
import styles from '../../styles/LoadingBadge.module.css';
import { Spinner } from './Spinner';

interface LoadingBadgeProps {
    /** A 24×24 stroke icon (`<svg viewBox="0 0 24 24">`) describing the work in progress. */
    icon: ReactNode;
    size?: number;
}

/** Decorative hero for blocking loaders: a spinner ring around a tinted icon tile. */
export const LoadingBadge = ({ icon, size = 68 }: LoadingBadgeProps) => (
    <div className={styles.badge} style={{ width: size, height: size }} aria-hidden="true">
        <Spinner size={size} thickness={2.5} className={styles.ring} />
        <div className={styles.tile}>{icon}</div>
    </div>
);
