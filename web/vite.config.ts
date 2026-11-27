/// <reference types="vitest/config" />
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

// The SDSS Science Archive Server sends no CORS headers, so the browser can't
// fetch cubes from it directly. Both the dev server and `vite preview` proxy
// same-origin `/sas/*` requests to it (see docs/plans/phase-1.md §4.4).
const sasProxy = {
  '/sas': {
    target: 'https://data.sdss.org',
    changeOrigin: true,
  },
};

export default defineConfig({
  plugins: [react()],
  server: { port: 5173, proxy: sasProxy },
  preview: { port: 4173, proxy: sasProxy },
  worker: { format: 'es' },
  test: {
    include: ['src/**/*.test.ts'],
  },
});
