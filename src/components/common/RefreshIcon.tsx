import React, { useEffect, useState } from 'react';
import { LuRefreshCcw } from 'react-icons/lu';
import styles from '../../styles/RefreshIcon.module.css';

interface RefreshIconProps {
    /** True while the refresh is running. */
    spinning: boolean;
    size?: number;
}

/**
 * Refresh icon that spins while a reload runs. It always completes the turn it is on, so a
 * fast refresh still gives a full, visible rotation and it never stops at an odd angle.
 */
export const RefreshIcon: React.FC<RefreshIconProps> = ({ spinning, size = 14 }) => {
    const [rotating, setRotating] = useState(spinning);

    useEffect(() => {
        if (spinning) setRotating(true);
    }, [spinning]);

    // Stop only at the end of a full turn (or when reduced motion ends the animation at once).
    const settle = () => {
        if (!spinning) setRotating(false);
    };

    return (
        <span
            className={rotating ? `${styles.icon} ${styles.spin}` : styles.icon}
            onAnimationIteration={settle}
            onAnimationEnd={settle}
            aria-hidden="true"
        >
            <LuRefreshCcw size={size} />
        </span>
    );
};
