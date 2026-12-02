import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { FullscreenLoader } from './FullscreenLoader';
import { Spinner } from './Spinner';

describe('FullscreenLoader', () => {
    it('renders nothing when hidden', () => {
        const { container } = render(<FullscreenLoader isVisible={false} message="Connecting..." />);
        expect(container).toBeEmptyDOMElement();
    });

    it('announces the message as a busy status with an optional detail', () => {
        render(<FullscreenLoader isVisible message="Connecting to Local PG..." detail="Opening SSH tunnel" />);
        const status = screen.getByRole('status');
        expect(status).toHaveAttribute('aria-busy', 'true');
        expect(status).toHaveTextContent('Connecting to Local PG...');
        expect(status).toHaveTextContent('Opening SSH tunnel');
    });

    it('does not inject global keyframes into the document', () => {
        const { container } = render(<FullscreenLoader isVisible />);
        expect(container.querySelector('style')).toBeNull();
    });
});

describe('Spinner', () => {
    it('is decorative without a label', () => {
        const { container } = render(<Spinner />);
        expect(container.querySelector('svg')).toHaveAttribute('aria-hidden', 'true');
        expect(screen.queryByRole('status')).toBeNull();
    });

    it('exposes a status role when labelled', () => {
        render(<Spinner label="Checking for updates" />);
        expect(screen.getByRole('status', { name: 'Checking for updates' })).toBeInTheDocument();
    });
});
