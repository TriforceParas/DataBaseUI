import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

// @ts-expect-error process is a nodejs global
const host = process.env.TAURI_DEV_HOST;

// https://vite.dev/config/
export default defineConfig(async () => ({
    plugins: [react()],
    build: {
        manifest: true,
    },

    // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
    //
    // 1. prevent Vite from obscuring rust errors
    clearScreen: false,
    // 2. tauri expects a fixed port, fail if that port is not available
    server: {
        port: 1420,
        strictPort: true,
        host: host || false,
        hmr: host
            ? {
                  protocol: 'ws',
                  host,
                  port: 1421,
              }
            : undefined,
        watch: {
            // 3. tell Vite to ignore watching `src-tauri`
            ignored: ['**/src-tauri/**'],
        },
    },
    test: {
        globals: true,
        environment: 'jsdom',
        setupFiles: './vitest.setup.ts',
        // The default `forks` pool cannot start its workers under Bun on Windows.
        pool: 'threads',
        // jsdom render tests take milliseconds alone but can exceed the 5s default on a
        // loaded machine (e.g. alongside a cargo build, or on small CI runners).
        testTimeout: 15000,
        coverage: {
            provider: 'v8',
            reporter: ['text', 'lcov', 'clover'], // SonarQube loves lcov
            extension: ['.ts', '.tsx'], // Explicitly include these
            include: ['src/**/*'], // Look in the src folder
            exclude: ['**/node_modules/**', 'src/main.tsx', 'src/vite-env.d.ts', '**/*.test.tsx'],
            all: true,
        },
    },
}));
