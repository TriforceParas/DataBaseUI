import styles from '../../styles/Spinner.module.css';

interface SpinnerProps {
    /** Rendered width and height in pixels. */
    size?: number;
    /** Ring thickness in pixels; defaults to a weight proportional to the size. */
    thickness?: number;
    /** Accessible label. Without one the spinner is decorative (the surrounding control should convey busy state). */
    label?: string;
    className?: string;
}

const VIEWBOX = 50;
const RADIUS = 20;

/**
 * The app's single loading indicator. It draws with `currentColor`, so it
 * matches whatever text or button it sits in.
 */
export const Spinner = ({ size = 16, thickness, label, className }: SpinnerProps) => {
    const strokePx = thickness ?? Math.max(1.75, size / 10);
    const strokeWidth = (strokePx * VIEWBOX) / size;

    return (
        <svg
            className={className ? `${styles.spinner} ${className}` : styles.spinner}
            width={size}
            height={size}
            viewBox={`0 0 ${VIEWBOX} ${VIEWBOX}`}
            fill="none"
            role={label ? 'status' : undefined}
            aria-label={label}
            aria-hidden={label ? undefined : true}
        >
            <circle className={styles.track} cx="25" cy="25" r={RADIUS} strokeWidth={strokeWidth} />
            <circle className={styles.arc} cx="25" cy="25" r={RADIUS} strokeWidth={strokeWidth} />
        </svg>
    );
};
